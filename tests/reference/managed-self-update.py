#!/usr/bin/env python3
"""Compare managed Pi self-update assertions with the Rust managed updater.

All Rust cases use a temporary immutable `releases-v1` root, a loopback HTTP
release server, and a fake Rust release archive. No upstream endpoint, npm
registry, Cargo installation, or real update is touched. The official leg runs
the pinned upstream Vitest source with its in-process fetch mocks; the pinned
standalone executable cannot be made to use those mocks.

Usage:
  python3 tests/reference/managed-self-update.py \
    --rust ../.cargo-target/debug/pi-port \
    --upstream /tmp/pi-v100-tag-current \
    --pi /tmp/pi-v100-darwin-reference/pi/pi \
    --output /tmp/managed-self-update-report.json

With `--distribution-manifest PATH` the runner also installs a genuine archive
written by `scripts/package_distribution.py` (manifest plus the archive next to
it) over the real `--rust` executable. The package must be built for this host
and carry a version newer than `--rust`. An invalid supplied manifest fails
the run. Build one from a scratch snapshot with a bumped crate
version without touching the checked-in `Cargo.toml`.
"""
from __future__ import annotations

import argparse, hashlib, http.server, json, os, platform, re, shutil
import subprocess, sys, tarfile, tempfile, threading, time, zipfile
from pathlib import Path


# The developer's own credentials and settings must not reach this script.
# `TYPO_AGENT_DIR` outranks `PI_CODING_AGENT_DIR` (`resources::agent_dir`) and `TYPO_OFFLINE` is
# honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped rather than pinned.
# Names are matched by shape, not listed: thirty key-shaped variables exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

MANAGED_TITLES = [
    "updates installer-managed Pi through a staged immutable release",
    "rejects a concurrent managed update",
    "rejects forced managed reinstalls",
    "keeps the managed release active when its update fails",
    "keeps npm self-updates non-managed when the managed environment is inherited",
]
MANAGED_CASES = MANAGED_TITLES[:4]
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = Path("packages/coding-agent/test/package-command-paths.test.ts")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def version_tuple(value: str) -> tuple[int, ...] | None:
    core = value.strip().lstrip("v").split("-", 1)[0].split("+", 1)[0]
    try:
        parts = tuple(int(part) for part in core.split("."))
    except ValueError:
        return None
    return parts + (0,) * (3 - len(parts)) if len(parts) < 3 else parts


def target_triple() -> str:
    system, machine = platform.system().lower(), platform.machine().lower()
    if system == "darwin":
        return "aarch64-apple-darwin" if machine in ("arm64", "aarch64") else "x86_64-apple-darwin"
    if system == "windows":
        return "x86_64-pc-windows-msvc"
    if machine in ("aarch64", "arm64"):
        return "aarch64-unknown-linux-gnu"
    return "x86_64-unknown-linux-gnu"


class Server:
    def __init__(self, root: Path):
        self.root = root
        self.requests: list[str] = []
        self.lock = threading.Lock()
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                path = self.path.split("?", 1)[0]
                with outer.lock:
                    outer.requests.append(path)
                relative = path.lstrip("/")
                candidate = (outer.root / relative).resolve()
                try:
                    candidate.relative_to(outer.root.resolve())
                except ValueError:
                    self.send_error(400)
                    return
                if not candidate.is_file():
                    self.send_error(404)
                    return
                body = candidate.read_bytes()
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Content-Type", "application/octet-stream")
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_args):
                pass

        self.httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()
        self.base = f"http://127.0.0.1:{self.httpd.server_port}"

    def clear(self):
        with self.lock:
            self.requests.clear()

    def count(self) -> list[str]:
        with self.lock:
            return list(self.requests)

    def close(self):
        self.httpd.shutdown()
        self.httpd.server_close()


class Checks:
    def __init__(self):
        self.rows: list[dict] = []

    def expect(self, condition, label: str):
        row = {"check": label, "ok": bool(condition)}
        self.rows.append(row)
        if not row["ok"]:
            raise AssertionError(label)


def command_env(root: Path, server: Server, agent: Path, extra: dict[str, str] | None = None) -> dict[str, str]:
    env = dict(_inherited())
    for key in list(env):
        if key.upper() in {
            "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "PI_MANAGED_INSTALL_ROOT",
            "PI_PACKAGE_DIR", "PI_INSTALLER_API_BASE", "PI_LATEST_VERSION_URL",
            "PI_OFFLINE", "PI_SKIP_VERSION_CHECK", "PI_CODING_AGENT_DIR",
        }:
            env.pop(key)
    env["PI_CODING_AGENT_DIR"] = str(agent)
    env["NO_PROXY"] = "127.0.0.1,localhost"
    env["no_proxy"] = "127.0.0.1,localhost"
    env["PI_MANAGED_INSTALL_ROOT"] = str(root)
    env["PI_INSTALLER_API_BASE"] = f"{server.base}/releases"
    env["PI_LATEST_VERSION_URL"] = f"{server.base}/latest-version"
    if extra:
        env.update(extra)
    return env


def run(rust: Path, root: Path, server: Server, agent: Path, args: list[str],
        extra: dict[str, str] | None = None, timeout: int = 120) -> dict:
    started = time.monotonic()
    result = subprocess.run(
        [str(rust), *args], cwd=root, env=command_env(root, server, agent, extra),
        capture_output=True, text=True, timeout=timeout,
    )
    return {
        "argv": [str(rust), *args],
        "exitCode": result.returncode,
        "stdout": result.stdout,
        "stderr": result.stderr,
        "seconds": round(time.monotonic() - started, 3),
    }


def write_marker(root: Path, marker: dict | None = None):
    (root / "managed-install.json").write_text(json.dumps(marker or {
        "kind": "pi-managed-install", "schemaVersion": 1, "layout": "releases-v1",
    }) + "\n")


def fixture(work: Path, rust: Path, old_version: str = "0.1.0") -> Path:
    root = work / "managed"
    shutil.rmtree(root, ignore_errors=True)
    old = root / "releases" / old_version
    (old / "bin").mkdir(parents=True)
    shutil.copy2(rust, old / "bin" / "pi-port")
    (old / "bin" / "pi-port").chmod(0o755)
    (old / "active.txt").write_text("previous immutable release\n")
    write_marker(root)
    (root / "current-version").write_text(f"{old_version}\n")
    return root


def archive_with_binary(target_root: Path, work: Path, name: str, version: str,
                        binary_version: str, extension: str = ".tar.gz") -> bytes:
    archive = work / name
    top = name.removesuffix(extension)
    payload = work / "payload"
    shutil.rmtree(payload, ignore_errors=True)
    (payload / "bin").mkdir(parents=True)
    binary = payload / "bin" / "pi-port"
    binary.write_text(f"#!/bin/sh\nprintf '%s\\n' {binary_version}\n")
    binary.chmod(0o755)
    (payload / "README.md").write_text("# fake rust pi-port release\n")
    long_doc = payload / "docs" / ("payload-check-" + "x" * 110 + ".md")
    long_doc.parent.mkdir()
    long_doc.write_text("pax long path\n")
    if extension == ".zip":
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zipped:
            for path in sorted(payload.rglob("*")):
                zipped.write(path, arcname=f"{top}/{path.relative_to(payload).as_posix()}")
    else:
        with tarfile.open(archive, "w:gz", format=tarfile.PAX_FORMAT) as tar:
            tar.add(payload, arcname=top)
    data = archive.read_bytes()
    target_root.mkdir(parents=True, exist_ok=True)
    (target_root / name).write_bytes(data)
    return data


def publish(served: Path, target: str, version: str, archive: bytes | None = None,
            binary_version: str | None = None, corrupt_archive: bool = False,
            work: Path | None = None, extension: str = ".tar.gz") -> dict:
    release = served / "releases" / version
    release.mkdir(parents=True, exist_ok=True)
    name = f"pi-port-{version}-{target}{extension}"
    if corrupt_archive:
        archive = b"this is not a gzip or tar archive\n"
        (release / name).write_bytes(archive)
    elif archive is None:
        assert work is not None and binary_version is not None
        archive = archive_with_binary(release, work, name, version, binary_version,
                                      extension=extension)
    else:
        (release / name).write_bytes(archive)
    manifest = {
        "name": release.name,
        "version": version,
        "target": target,
        "binary": "bin/pi-port",
        "archive": name,
        "sha256": hashlib.sha256(archive).hexdigest(),
        "size_bytes": len(archive),
    }
    (release / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    (served / "latest-version").write_text(json.dumps({"version": version}) + "\n")
    return manifest


def managed_case(work: Path, rust: Path, server: Server, target: str, version: str,
                 setup, invoke, verify, title: str) -> dict:
    checks = Checks()
    root = fixture(work, rust)
    server.clear()
    detail = setup(root, work) or {}
    before_current = (root / "current-version").read_text()
    before_old = sha256(root / "releases" / "0.1.0" / "bin" / "pi-port")
    executable = root / "releases" / "0.1.0" / "bin" / "pi-port"
    result = run(executable, root, server, work / "agent", invoke)
    detail.update(result)
    detail["requests"] = server.count()
    verify(checks, root, result, before_current, before_old, detail)
    return {"title": title, "status": "passed", "checks": checks.rows, **detail}


def report_replacements(work: Path, rust: Path, args) -> list[tuple[str, str]]:
    replacements = [(str(work), "{work}"), (str(work.resolve()), "{work}"),
                    (str(rust), "{rust}")]
    for label, value in (("{upstream}", args.upstream), ("{pi}", args.pi)):
        if value:
            replacements.extend([(str(value), label), (str(value.resolve()), label)])
    if args.distribution_manifest:
        manifest = args.distribution_manifest.resolve()
        replacements.extend([(str(manifest), "{distributionManifest}"),
                             (str(manifest.parent), "{distribution}")])
    return replacements


def sanitize(value, replacements):
    if isinstance(value, str):
        for old, new in sorted(replacements, key=lambda pair: len(pair[0]), reverse=True):
            value = value.replace(old, new)
        return value
    if isinstance(value, list):
        return [sanitize(item, replacements) for item in value]
    if isinstance(value, dict):
        return {key: sanitize(item, replacements) for key, item in value.items()}
    return value


def distribution_case(work: Path, rust: Path, server: Server, served: Path, target: str,
                      rust_version: str, manifest_path: Path):
    """Install a genuine package_distribution.py archive over the real --rust binary."""
    manifest = json.loads(manifest_path.read_text())
    required = [key for key in ("version", "target", "archive", "sha256", "binary", "files")
                if key not in manifest]
    if required:
        raise ValueError(f"Invalid distribution manifest: {manifest_path.name} lacks {required}; "
                      "pass the per-target manifest written by package_distribution.py.")
    version = str(manifest["version"])
    local, remote = version_tuple(rust_version), version_tuple(version)
    if manifest.get("target") != target:
        raise ValueError(f"Invalid distribution manifest: {manifest_path.name} is built for "
                      f"{manifest.get('target')}, this host is {target}.")
    if local is None or remote is None or remote <= local:
        raise ValueError(f"Invalid distribution manifest: {manifest_path.name} version {version} "
                      f"is not newer than the running {rust_version}.")
    archive_path = manifest_path.parent / str(manifest["archive"])
    if not archive_path.is_file():
        raise ValueError(f"Distribution archive {archive_path.name} is missing.")
    archive = archive_path.read_bytes()
    if hashlib.sha256(archive).hexdigest() != manifest["sha256"]:
        raise ValueError(f"Invalid distribution manifest: archive {archive_path.name} does not "
                      "match the manifest sha256.")
    files = {row["path"]: row for row in manifest.get("files", [])}
    if not files:
        raise ValueError(f"{manifest_path.name} records no file hashes.")

    # Serve the archive and manifest exactly as the packager wrote them. The
    # GitHub latest-release response is a v-tag; once it is consumed the
    # matching per-target manifest and archive are the only downloads.
    release = served / "releases" / version
    release.mkdir(parents=True, exist_ok=True)
    (release / str(manifest["archive"])).write_bytes(archive)
    (release / manifest_path.name).write_text(json.dumps(manifest, indent=2) + "\n")
    (served / "latest-version").write_text(json.dumps({"tag_name": f"v{version}"}) + "\n")

    checks = Checks()
    root = fixture(work, rust, old_version=rust_version)
    server.clear()
    previous = root / "releases" / rust_version / "bin" / "pi-port"
    before_old = sha256(previous)
    before_releases = sorted(path.name for path in (root / "releases").iterdir())
    first = run(previous, root, server, work / "agent", ["update", "--self"])
    first_requests = server.count()

    checks.expect(first["exitCode"] == 0, "distribution update exits successfully")
    checks.expect(f"Updated pi-port from {rust_version} to {version}" in first["stdout"],
                  "distribution update reports the version pair")
    checks.expect(first["stderr"] == "", "distribution update has no error output")
    checks.expect((root / "current-version").read_text() == f"{version}\n",
                  "distribution update activates the released version")
    checks.expect(bool(first_requests) and first_requests[0].endswith("/latest-version"),
                  "the GitHub v-tag lookup happens first")
    manifest_request = f"/releases/{version}/{manifest_path.name}"
    archive_request = f"/releases/{version}/{manifest['archive']}"
    checks.expect(manifest_request in first_requests,
                  "the matching per-target manifest is served")
    checks.expect(archive_request in first_requests,
                  "the matching target archive is served")
    if manifest_request in first_requests and archive_request in first_requests:
        checks.expect(
            first_requests.index(manifest_request) < first_requests.index(archive_request),
            "the manifest is fetched before its archive")

    installed = root / "releases" / version
    actual = {path.relative_to(installed).as_posix(): sha256(path)
              for path in sorted(installed.rglob("*"))
              if path.is_file() and not path.is_symlink()}
    checks.expect(sorted(actual) == sorted(files),
                  "the release holds exactly the manifest's files")
    mismatched = [path for path, digest in actual.items()
                  if path in files and digest != files[path]["sha256"]]
    checks.expect(not mismatched, "every installed file matches its manifest sha256")
    sized = [path for path, row in files.items()
             if path in actual and (installed / path).stat().st_size != row["size_bytes"]]
    checks.expect(not sized, "every installed file matches its manifest size")
    checks.expect(not (installed / manifest["binary"]).is_symlink(),
                  "the installed executable is a real file")

    version_output = subprocess.run([str(installed / manifest["binary"]), "--version"],
                                    check=True, capture_output=True, text=True).stdout.strip()
    checks.expect(version_output == version,
                  "the installed executable reports the released version")
    checks.expect(sha256(previous) == before_old, "the previous executable is unchanged")
    checks.expect((root / "releases" / rust_version / "active.txt").is_file(),
                  "the previous release stays in place")
    checks.expect(sorted(path.name for path in (root / "releases").iterdir())
                  == sorted(before_releases + [version]),
                  "activation adds exactly one release")
    checks.expect(list((root / "staging").iterdir()) == [], "distribution staging is empty")
    checks.expect(not (root / "update.lock").exists(),
                  "distribution update releases its lock")

    server.clear()
    activated = installed / manifest["binary"]
    second = run(activated, root, server, work / "agent", ["update", "--self"])
    second_requests = server.count()
    checks.expect(second["exitCode"] == 0,
                  "second launch of the activated executable exits successfully")
    checks.expect(f"already up to date (v{version})" in second["stdout"],
                  "second launch reports the activated version as current")
    checks.expect((root / "current-version").read_text() == f"{version}\n",
                  "second launch leaves current-version unchanged")
    checks.expect(second_requests == ["/latest-version"],
                  "second launch fetches only the version pointer")
    checks.expect(sorted(path.name for path in (root / "releases").iterdir())
                  == sorted(before_releases + [version]),
                  "second launch installs nothing")

    case = {
        "title": "Rust: genuine distribution package from scripts/package_distribution.py",
        "status": "passed",
        "checks": checks.rows,
        "distribution": {
            "manifest": str(manifest_path),
            "version": version,
            "target": target,
            "archive": str(manifest["archive"]),
            "archiveSha256": manifest["sha256"],
            "files": len(files),
            "previousExecutableSha256": before_old,
            "sourceRevision": manifest.get("source_revision"),
        },
        "firstLaunch": first,
        "firstRequests": first_requests,
        "secondLaunch": second,
        "secondRequests": second_requests,
    }
    return case


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--upstream", type=Path)
    parser.add_argument("--pi", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--distribution-manifest", type=Path,
                        help="manifest.json written by scripts/package_distribution.py")
    args = parser.parse_args()

    rust = args.rust.resolve()
    if not rust.is_file():
        raise SystemExit(f"rust binary not found: {rust}")
    rust_version = subprocess.run([str(rust), "--version"], check=True, capture_output=True,
                                  text=True).stdout.strip()
    target = target_triple()
    started = time.monotonic()

    with tempfile.TemporaryDirectory(prefix="pi-managed-self-update-") as temporary:
        work = Path(temporary)
        served = work / "served"
        served.mkdir()
        (work / "agent").mkdir()
        server = Server(served)
        report = {
            "schemaVersion": 1,
            "suite": str(SUITE),
            "pin": PIN,
            "rust": {"path": str(rust), "version": rust_version, "sha256": sha256(rust)},
            "target": target,
            "official": None,
            "rustCases": [],
            "notes": [],
        }
        try:
            # 1. Immutable staged release, including stale lock recovery,
            # abandoned staging cleanup, checksum, extraction, smoke test, and
            # atomic current-version activation.
            version = "9.9.9"
            publish(served, target, version, binary_version=version, work=work)

            # GitHub releases publish the per-target manifest next to the archive.
            # The custom API base keeps this fixture entirely on loopback.
            release_dir = served / "releases" / version
            (release_dir / "manifest.json").rename(release_dir / f"pi-port-{version}-{target}.manifest.json")
            (served / "latest-version").write_text(json.dumps({"tag_name": f"v{version}"}) + "\n")

            def setup_success(root: Path, work: Path):
                (root / "staging" / "update-abandoned").mkdir(parents=True)
                (root / "staging" / "update-abandoned" / "partial").write_text("partial\n")
                lock = root / "update.lock"
                lock.mkdir()
                os.utime(lock, (0, 0))

            def verify_success(checks: Checks, root: Path, result: dict,
                               before_current: str, before_old: str, detail: dict):
                checks.expect(result["exitCode"] == 0, "managed update exits successfully")
                checks.expect((root / "current-version").read_text() == f"{version}\n",
                              "current-version is atomically advanced")
                checks.expect((root / "releases" / version / "bin" / "pi-port").is_file(),
                              "target release contains the Rust executable")
                activated = subprocess.run(
                    [str(root / "releases" / version / "bin" / "pi-port"), "--version"],
                    check=True, capture_output=True, text=True).stdout.strip()
                checks.expect(activated == version, "activated Rust executable reports the target version")
                checks.expect((root / "releases" / "0.1.0" / "active.txt").is_file(),
                              "previous release remains immutable and active")
                checks.expect(sha256(root / "releases" / "0.1.0" / "bin" / "pi-port") == before_old,
                              "previous release executable is unchanged")
                checks.expect(list((root / "staging").iterdir()) == [],
                              "staging is empty after success")
                checks.expect(not (root / "update.lock").exists(), "update lock is released")
                checks.expect("Updated pi-port from 0.1.0 to 9.9.9" in result["stdout"],
                              "success message matches the update pair")
                checks.expect(result["stderr"] == "", "successful update has no error output")
                checks.expect(any(path.endswith(f"/pi-port-{version}-{target}.manifest.json")
                                  for path in detail["requests"]), "per-target manifest fetched after HTTP 404")
                checks.expect(any(path.endswith("/manifest.json") for path in detail["requests"]),
                              "release manifest was fetched from the loopback server")
                checks.expect(any(path.endswith(f"pi-port-{version}-{target}.tar.gz")
                                  for path in detail["requests"]),
                              "Rust-owned target archive was fetched from the loopback server")
                long_doc = root / "releases" / version / "docs" / (
                    "payload-check-" + "x" * 110 + ".md")
                checks.expect(long_doc.is_file(),
                              "PAX long-path payload survives extraction")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version, setup_success,
                ["update", "--self"], verify_success,
                "Rust: staged immutable release (incl. stale lock recovery)"))

            def setup_startup(root: Path, _work: Path):
                (root / "staging" / "update-abandoned").mkdir(parents=True)
                (root / "staging" / "other").mkdir()

            def verify_startup(checks, root, result, before_current, before_old, detail):
                checks.expect(result["exitCode"] == 0, "normal managed startup succeeds")
                checks.expect(not (root / "staging" / "update-abandoned").exists(), "startup clears abandoned update")
                checks.expect((root / "staging" / "other").is_dir(), "startup preserves other staging")
                checks.expect(not detail["requests"], "cleanup is local")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version, setup_startup, ["--version"],
                verify_startup, "Rust: cleanup on managed startup"))

            # 2. A live lock rejects without touching staging or the release.
            version2 = "9.9.10"
            publish(served, target, version2, binary_version=version2, work=work)

            def setup_lock(root: Path, _work: Path):
                (root / "update.lock").mkdir()

            def verify_lock(checks: Checks, root: Path, result: dict,
                            before_current: str, before_old: str, detail: dict):
                checks.expect(result["exitCode"] == 1, "concurrent update fails")
                checks.expect((root / "current-version").read_text() == before_current,
                              "concurrent update leaves current-version unchanged")
                checks.expect(not (root / "releases" / version2).exists(),
                              "concurrent update creates no target release")
                checks.expect("Another managed Pi update is already running." in result["stderr"],
                              "concurrent error matches the pinned assertion")
                checks.expect(not any(path.endswith(".tar.gz") for path in detail["requests"]),
                              "concurrent update downloads no archive")
                checks.expect(not any(path.endswith("/manifest.json") for path in detail["requests"]),
                              "concurrent update downloads no manifest")
                checks.expect("Updated pi-port from" not in result["stdout"],
                              "concurrent update never reports success")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version2, setup_lock,
                ["update", "--self"], verify_lock,
                "Rust: rejects a concurrent managed update"))

            # 3. --force is rejected before any version request.
            version3 = "9.9.11"
            publish(served, target, version3, binary_version=version3, work=work)

            def setup_force(root: Path, _work: Path):
                pass

            def verify_force(checks: Checks, root: Path, result: dict,
                             before_current: str, before_old: str, detail: dict):
                checks.expect(result["exitCode"] == 1, "forced managed update fails")
                checks.expect("Managed pi installations do not support --force" in result["stderr"],
                              "forced error matches the pinned assertion")
                checks.expect((root / "current-version").read_text() == before_current,
                              "forced update leaves current-version unchanged")
                checks.expect(not (root / "releases" / version3).exists(),
                              "forced update creates no release")
                checks.expect(detail["requests"] == [],
                              "forced update performs no version or artifact request")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version3, setup_force,
                ["update", "--self", "--force"], verify_force,
                "Rust: rejects forced managed reinstalls before fetch"))

            # 4. Failed extraction rolls back without changing active state.
            version4 = "9.9.12"
            publish(served, target, version4, corrupt_archive=True)

            def verify_rollback_extract(checks: Checks, root: Path, result: dict,
                                        before_current: str, before_old: str, detail: dict):
                checks.expect(result["exitCode"] == 1, "failed extraction exits unsuccessfully")
                checks.expect("Could not extract managed release archive" in result["stderr"],
                              "extraction error is reported")
                checks.expect((root / "current-version").read_text() == before_current,
                              "failed extraction keeps the previous current-version")
                checks.expect(not (root / "releases" / version4).exists(),
                              "failed extraction leaves no target release")
                checks.expect(list((root / "staging").iterdir()) == [],
                              "failed extraction removes the staging directory")
                checks.expect("Updated pi-port from" not in result["stdout"],
                              "failed extraction never reports success")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version4, lambda root, work: None,
                ["update", "--self"], verify_rollback_extract,
                "Rust: keeps the active release when extraction fails"))

            # 5. A downloaded executable with the wrong version never activates.
            version5 = "9.9.13"
            publish(served, target, version5, binary_version="9.9.8", work=work)

            def verify_rollback_smoke(checks: Checks, root: Path, result: dict,
                                      before_current: str, before_old: str, detail: dict):
                checks.expect(result["exitCode"] == 1, "failed executable check exits unsuccessfully")
                checks.expect("smoke test returned version 9.9.8; expected 9.9.13." in result["stderr"],
                              "executable check reports the version mismatch")
                checks.expect((root / "current-version").read_text() == before_current,
                              "failed executable check keeps the previous current-version")
                checks.expect(not (root / "releases" / version5).exists(),
                              "failed executable check leaves no target release")
                checks.expect(list((root / "staging").iterdir()) == [],
                              "failed executable check removes the staging directory")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version5, lambda root, work: None,
                ["update", "--self"], verify_rollback_smoke,
                "Rust: verifies the downloaded executable before activation"))

            # 6. Strict marker validation fails closed before any fetch.
            version6 = "9.9.14"
            publish(served, target, version6, binary_version=version6, work=work)

            def setup_bad_marker(root: Path, _work: Path):
                write_marker(root, {
                    "kind": "pi-managed-install", "schemaVersion": 2, "layout": "releases-v1",
                })

            def verify_bad_marker(checks: Checks, root: Path, result: dict,
                                  before_current: str, before_old: str, detail: dict):
                checks.expect(result["exitCode"] == 1, "invalid marker is rejected")
                checks.expect("Invalid managed install marker" in result["stderr"],
                              "invalid marker error names the marker")
                checks.expect(detail["requests"] == [], "invalid marker performs no network request")
                checks.expect((root / "current-version").read_text() == before_current,
                              "invalid marker leaves current-version unchanged")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version6, setup_bad_marker,
                ["update", "--self"], verify_bad_marker,
                "Rust: fails closed on an invalid managed marker"))

            # 7. Exercise the Windows-style zip artifact through bsdtar. GNU tar
            # on Linux does not read zip, but Linux releases use .tar.gz.
            tar_version = subprocess.run(["tar", "--version"], capture_output=True,
                                          text=True).stdout.lower()
            if "bsdtar" in tar_version:
                version_zip = "9.9.15"
                publish(served, target, version_zip, binary_version=version_zip,
                        work=work, extension=".zip")

                def verify_zip(checks: Checks, root: Path, result: dict,
                               before_current: str, before_old: str, detail: dict):
                    checks.expect(result["exitCode"] == 0, "zip artifact update exits successfully")
                    checks.expect((root / "current-version").read_text() == f"{version_zip}\n",
                                  "zip artifact advances current-version")
                    checks.expect((root / "releases" / version_zip / "bin" / "pi-port").is_file(),
                                  "zip artifact installs bin/pi-port")
                    checks.expect(any(path.endswith(".zip") for path in detail["requests"]),
                                  "zip artifact is fetched from the loopback server")

                report["rustCases"].append(managed_case(
                    work, rust, server, target, version_zip, lambda root, work: None,
                    ["update", "--self"], verify_zip,
                    "Rust: Windows-style .zip artifact extraction"))
            else:
                report["notes"].append("Zip extraction not exercised: tar is not bsdtar.")

            # 8. An inherited managed root does not capture a different install.
            root = fixture(work, rust)
            outside = work / "outside" / "bin"
            outside.mkdir(parents=True)
            outside_binary = outside / "pi-port"
            shutil.copy2(rust, outside_binary)
            outside_binary.chmod(0o755)
            server.clear()
            result = run(outside_binary, root, server, work / "agent", ["update", "--self"],
                         extra={"PI_PACKAGE_DIR": str(root / "releases" / "0.1.0")})
            checks = Checks()
            checks.expect(result["exitCode"] == 1, "outside executable is not managed")
            checks.expect("cannot self-update this installation" in result["stderr"],
                          "outside executable falls back to the Cargo self-update path")
            checks.expect(server.count() == [], "outside executable performs no managed fetch")
            checks.expect((root / "current-version").read_text() == "0.1.0\n",
                          "outside executable leaves managed state unchanged")
            report["rustCases"].append({
                "title": "Rust: inherited managed root does not capture another installation",
                "status": "passed", "checks": checks.rows, **result,
                "requests": server.count(),
            })

            # 9. A package directory outside releases also cannot redirect us.
            root = fixture(work, rust)
            outside_package = work / "outside-package"
            outside_package.mkdir()
            server.clear()
            result = run(root / "releases" / "0.1.0" / "bin" / "pi-port",
                         root, server, work / "agent", ["update", "--self"],
                         extra={"PI_PACKAGE_DIR": str(outside_package)})
            checks = Checks()
            checks.expect(result["exitCode"] == 1, "outside package directory is not managed")
            checks.expect("cannot self-update this installation" in result["stderr"],
                          "outside package directory falls back to the Cargo path")
            checks.expect(server.count() == [], "outside package directory performs no managed fetch")
            checks.expect((root / "current-version").read_text() == "0.1.0\n",
                          "outside package directory leaves managed state unchanged")
            report["rustCases"].append({
                "title": "Rust: package directory outside releases is not managed",
                "status": "passed", "checks": checks.rows, **result,
                "requests": server.count(),
            })

            # 10. The archive download lands on a fixed staging name. Serve a
            # non-archive payload from an absolute URL whose basename differs
            # from the manifest archive name; the extraction error must name
            # the fixed local path, never the URL basename.
            version_fixed = "9.9.16"
            fixed_dir = served / "releases" / version_fixed
            fixed_dir.mkdir(parents=True, exist_ok=True)
            fixed_body = b"this is not a compressed archive\n"
            (fixed_dir / "real-payload.tgz").write_bytes(fixed_body)
            (fixed_dir / f"pi-port-{version_fixed}-{target}.manifest.json").write_text(
                json.dumps({
                    "name": f"pi-port-{version_fixed}-{target}",
                    "version": version_fixed,
                    "target": target,
                    "binary": "bin/pi-port",
                    "archive": f"{server.base}/releases/{version_fixed}/real-payload.tgz",
                    "sha256": hashlib.sha256(fixed_body).hexdigest(),
                    "size_bytes": len(fixed_body),
                }, indent=2) + "\n")
            (served / "latest-version").write_text(
                json.dumps({"tag_name": f"v{version_fixed}"}) + "\n")

            def verify_fixed_staging(checks: Checks, root: Path, result: dict,
                                     before_current: str, before_old: str, detail: dict):
                staged_names = re.findall(r"staging/update-[^/\s]+/([^\s:/]+):", result["stderr"])
                checks.expect(result["exitCode"] == 1, "fixed staging download fails extraction")
                checks.expect("Could not extract managed release archive" in result["stderr"],
                              "the extraction failure is reported")
                checks.expect("archive" in staged_names,
                              "the download uses the fixed staging filename")
                checks.expect("real-payload.tgz" not in result["stderr"],
                              "the archive URL does not choose the local filename")
                checks.expect(any(path.endswith("/real-payload.tgz") for path in detail["requests"]),
                              "the manifest-declared archive URL was fetched")
                checks.expect((root / "current-version").read_text() == before_current,
                              "fixed staging failure keeps current-version")
                checks.expect(not (root / "releases" / version_fixed).exists(),
                              "fixed staging failure installs no release")
                checks.expect(list((root / "staging").iterdir()) == [],
                              "fixed staging failure cleans the staging directory")
                checks.expect("Updated pi-port from" not in result["stdout"],
                              "fixed staging failure never reports success")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version_fixed, lambda root, work: None,
                ["update", "--self"], verify_fixed_staging,
                "Rust: downloads the archive to a fixed staging filename"))

            # 11. Reusing an already-present release refuses a symlink.
            version_symlink_dir = "9.9.17"
            publish(served, target, version_symlink_dir, binary_version=version_symlink_dir,
                    work=work)
            symlink_dir_payload = work / "symlink-dir-payload"
            (symlink_dir_payload / "bin").mkdir(parents=True, exist_ok=True)
            symlink_dir_binary = symlink_dir_payload / "bin" / "pi-port"
            symlink_dir_binary.write_text(f"#!/bin/sh\nprintf '%s\\n' {version_symlink_dir}\n")
            symlink_dir_binary.chmod(0o755)

            def setup_symlink_dir(root: Path, _work: Path):
                (root / "releases" / version_symlink_dir).symlink_to(
                    symlink_dir_payload, target_is_directory=True)

            def verify_symlink_dir(checks: Checks, root: Path, result: dict,
                                   before_current: str, before_old: str, detail: dict):
                checks.expect(result["exitCode"] == 1, "symlinked release reuse fails")
                checks.expect(f"Refusing to reuse managed release {version_symlink_dir}"
                              in result["stderr"], "the refusal names the release")
                checks.expect("is a symlink" in result["stderr"],
                              "the refusal names the symlink")
                checks.expect((root / "current-version").read_text() == before_current,
                              "symlinked release reuse keeps current-version")
                checks.expect((root / "releases" / version_symlink_dir).is_symlink(),
                              "the symlinked release is not adopted or rewritten")
                checks.expect(not any(path.endswith(".tar.gz") or path.endswith(".manifest.json")
                                      for path in detail["requests"]),
                              "symlinked release reuse downloads nothing")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version_symlink_dir, setup_symlink_dir,
                ["update", "--self"], verify_symlink_dir,
                "Rust: release reuse refuses a symlinked release"))

            # 12. A real release directory whose executable is a symlink is
            # refused before activation as well.
            version_symlink_binary = "9.9.18"
            publish(served, target, version_symlink_binary, binary_version=version_symlink_binary,
                    work=work)
            symlink_bin_payload = work / "symlink-bin-payload"
            symlink_bin_payload.mkdir(parents=True, exist_ok=True)
            symlink_bin_target = symlink_bin_payload / "pi-port"
            symlink_bin_target.write_text(
                f"#!/bin/sh\nprintf '%s\\n' {version_symlink_binary}\n")
            symlink_bin_target.chmod(0o755)

            def setup_symlink_binary(root: Path, _work: Path):
                release = root / "releases" / version_symlink_binary
                (release / "bin").mkdir(parents=True)
                (release / "bin" / "pi-port").symlink_to(symlink_bin_target)

            def verify_symlink_binary(checks: Checks, root: Path, result: dict,
                                      before_current: str, before_old: str, detail: dict):
                checks.expect(result["exitCode"] == 1, "symlinked executable reuse fails")
                checks.expect("is a symlink" in result["stderr"],
                              "the refusal names the symlinked executable")
                checks.expect((root / "current-version").read_text() == before_current,
                              "symlinked executable reuse keeps current-version")
                checks.expect(not any(path.endswith(".tar.gz") or path.endswith(".manifest.json")
                                      for path in detail["requests"]),
                              "symlinked executable reuse downloads nothing")

            report["rustCases"].append(managed_case(
                work, rust, server, target, version_symlink_binary, setup_symlink_binary,
                ["update", "--self"], verify_symlink_binary,
                "Rust: release reuse refuses a symlinked executable"))

            # 13. A genuine package_distribution.py archive, when supplied.
            if args.distribution_manifest:
                manifest_path = args.distribution_manifest.resolve()
                report["rustCases"].append(distribution_case(
                    work, rust, server, served, target, rust_version, manifest_path))
            else:
                report["notes"].append(
                    "Distribution leg skipped (--distribution-manifest not supplied).")

            # Official leg: pinned TS source and the suite's fetch mocks.
            if args.upstream:
                upstream = args.upstream.resolve()
                copy = work / "upstream"
                started_copy = time.monotonic()
                if sys.platform == "darwin":
                    cloned = subprocess.run(["cp", "-c", "-R", str(upstream), str(copy)],
                                            capture_output=True)
                else:
                    cloned = None
                if cloned is None or cloned.returncode:
                    shutil.rmtree(copy, ignore_errors=True)
                    shutil.copytree(upstream, copy, symlinks=True)
                copy_seconds = round(time.monotonic() - started_copy, 3)
                if not (copy / SUITE).is_file():
                    raise RuntimeError(f"upstream suite not found under {upstream}")
                node = shutil.which("node")
                if not node:
                    raise RuntimeError("node not found on PATH")
                env = {key: value for key, value in _inherited().items()
                       if not key.startswith("PI_S9AD_")}
                for key in ("PI_CODING_AGENT_DIR", "PI_CODING_AGENT_SESSION_DIR",
                            "PI_PACKAGE_DIR", "PI_OFFLINE", "PI_SKIP_VERSION_CHECK",
                            "PI_MANAGED_INSTALL_ROOT", "PI_INSTALLER_API_BASE"):
                    env.pop(key, None)
                output = work / "official.json"
                log = work / "official.log"
                started_official = time.monotonic()
                with log.open("wb") as stream:
                    proc = subprocess.run([
                        node, str(copy / "node_modules/vitest/vitest.mjs"), "run",
                        "test/package-command-paths.test.ts", "--reporter=json",
                        f"--outputFile={output}",
                    ], cwd=copy / "packages/coding-agent", env=env,
                       stdout=stream, stderr=subprocess.STDOUT, timeout=300)
                official_seconds = round(time.monotonic() - started_official, 3)
                data = json.loads(output.read_text())
                rows = {row["title"]: row for row in data["testResults"][0]["assertionResults"]}
                official_cases = []
                for title in MANAGED_TITLES:
                    row = rows.get(title)
                    official_cases.append({
                        "title": title,
                        "status": row["status"] if row else "missing",
                        "durationMs": row.get("duration") if row else None,
                    })
                report["official"] = {
                    "upstream": str(upstream),
                    "head": subprocess.run(["git", "-C", str(upstream), "rev-parse", "HEAD"],
                                           capture_output=True, text=True).stdout.strip(),
                    "suite": str(SUITE),
                    "copySeconds": copy_seconds,
                    "seconds": official_seconds,
                    "exitCode": proc.returncode,
                    "total": data.get("numTotalTests"),
                    "cases": official_cases,
                    "note": ("The pinned TypeScript source is exercised with Vitest's in-process "
                             "fetch mocks. The standalone executable does not expose those hooks."),
                }
                if args.pi:
                    pi = args.pi.resolve()
                    pi_version = subprocess.run([str(pi), "--version"], check=True,
                                                capture_output=True, text=True).stdout.strip()
                    report["official"]["executable"] = {
                        "path": str(pi), "version": pi_version, "sha256": sha256(pi),
                    }
                if any(case["status"] != "passed" for case in official_cases):
                    raise RuntimeError("official managed cases did not all pass")
            else:
                report["notes"].append("Official upstream leg skipped (--upstream not supplied).")

            failed = [case for case in report["rustCases"] if case["status"] != "passed"]
            if failed:
                raise RuntimeError(f"Rust managed cases failed: {[c['title'] for c in failed]}")
        except Exception as error:
            report["error"] = f"{type(error).__name__}: {error}"
            report["seconds"] = round(time.monotonic() - started, 3)
            replacements = report_replacements(work, rust, args)
            report = sanitize(report, replacements)
            if args.output:
                args.output.parent.mkdir(parents=True, exist_ok=True)
                args.output.write_text(json.dumps(report, indent=2) + "\n")
            print(json.dumps(report, indent=2))
            return 1
        finally:
            server.close()

        report["seconds"] = round(time.monotonic() - started, 3)
        report["summary"] = {
            "rustCases": len(report["rustCases"]),
            "rustPassed": sum(case["status"] == "passed" for case in report["rustCases"]),
            "officialManagedCases": len(report["official"]["cases"]) if report["official"] else 0,
            "officialManagedPassed": (sum(case["status"] == "passed"
                                          for case in report["official"]["cases"])
                                      if report["official"] else 0),
        }
        replacements = report_replacements(work, rust, args)
        report = sanitize(report, replacements)
        text = json.dumps(report, indent=2) + "\n"
        if args.output:
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(text)
        print(text)
        return 0


if __name__ == "__main__":
    raise SystemExit(main())

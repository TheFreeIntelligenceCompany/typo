#!/usr/bin/env python3
"""Reusable release gate: bind native artifacts to a source revision.

Usage:
  python3 benchmarks/verify_release.py /path/to/pi /path/to/pi-port \
      --candidate-revision <full-sha-that-built-candidate> \
      [--strict] [--json /tmp/release-manifest.json]

This gate never builds anything and never touches the network. It records
full SHA-256 hashes, native file format/architecture, `--version` output
(run with a synthetic loopback-style fixture credential only), Cargo
metadata, attribution files, benchmark harness presence, and the GitHub
platform workflow invariants. The JSON manifest is the only provenance
binding: this port's binary does not embed a git revision, so formal
release numbers may only be quoted alongside a manifest whose
``candidate_revision`` was supplied for the binary that was measured.

Exit codes: 0 = pass (warnings allowed), 1 = hard check failed,
2 = --strict provenance check failed (dirty tree or missing/mismatched revision).
"""
import argparse
import ast
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import struct
import subprocess
import sys
import tempfile

try:
    import tomllib
except ModuleNotFoundError:  # Python < 3.11 fallback: parse two fields only.
    tomllib = None

EXPECTED_REFERENCE_VERSION = "1.0.0"
# Attribution/license notices recorded in RELEASE_AUDIT.md. Existence only;
# contents are checked for the project LICENSE and README/HANDOFF credit.
UPSTREAM_NOTICES = [
    "tests/reference/LICENSE",
    "assets/compaction/LICENSE",
    "assets/themes/LICENSE",
    "vendor/pi-ai/LICENSE",
    "vendor/pi-tui/LICENSE",
    "src/edit/JSDIFF-LICENSE",
    "assets/export/vendor/marked.LICENSE",
    "assets/export/vendor/highlight.LICENSE",
]
WORKFLOW_INVARIANTS = [
    ("cargo test --locked --no-fail-fast", "full Cargo test gate"),
    ("cargo build --locked --release", "release build gate"),
    ("RUNNER_ARCH", "runner architecture check"),
    ("workflow_dispatch", "on-demand dispatch only"),
]


def sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def detect_format(path):
    """Return (format, arch) from magic bytes; never shells out to `file`."""
    with open(path, "rb") as handle:
        head = handle.read(64 * 1024)
    if head[:4] in (b"\xfe\xed\xfa\xcf", b"\xcf\xfa\xed\xfe"):
        # 64-bit Mach-O: cputype is a little/big-endian u32 at offset 4.
        endian = "<" if head[:4] == b"\xcf\xfa\xed\xfe" else ">"
        cputype = struct.unpack_from(endian + "I", head, 4)[0]
        arch = {0x0100000C: "arm64", 0x01000007: "x86_64"}.get(cputype, f"cpu-{cputype:#x}")
        return "Mach-O", arch
    if head[:4] == b"\xca\xfe\xba\xbe":
        return "Mach-O fat", "multi-arch"
    if head[:4] == b"\x7fELF":
        machine = struct.unpack_from("<H", head, 18)[0]
        arch = {0xB7: "arm64", 0x3E: "x86_64", 0x28: "arm"}.get(machine, f"machine-{machine}")
        return "ELF", arch
    if head[:2] == b"MZ":
        pe_offset = struct.unpack_from("<I", head, 0x3C)[0]
        if head[pe_offset:pe_offset + 4] == b"PE\x00\x00":
            machine = struct.unpack_from("<H", head, pe_offset + 4)[0]
            arch = {0xAA64: "arm64", 0x8664: "x86_64"}.get(machine, f"machine-{machine:#x}")
            return "PE", arch
        return "PE (unparsed)", "unknown"
    return "unknown", "unknown"


def expected_native():
    system, machine = sys.platform, platform.machine().lower()
    fmt = "Mach-O" if system == "darwin" else "ELF" if system.startswith("linux") else "PE" if system == "win32" else None
    arch = {"arm64": "arm64", "aarch64": "arm64", "x86_64": "x86_64", "amd64": "x86_64"}.get(machine)
    return fmt, arch


def run_version(binary):
    with tempfile.TemporaryDirectory(prefix="pi-release-gate-") as tmp:
        profile = Path(tmp)
        env = dict(PATH=os.environ.get("PATH", ""), HOME=str(profile),
                   PI_CODING_AGENT_DIR=str(profile / "agent"), PI_OFFLINE="1",
                   PI_SKIP_VERSION_CHECK="1", NO_COLOR="1",
                   OPENROUTER_API_KEY="fixture")
        result = subprocess.run([str(binary), "--version"], env=env,
                                capture_output=True, timeout=15)
    if result.returncode != 0:
        raise ValueError(f"{binary} --version exited {result.returncode}: "
                         f"{result.stderr.decode(errors='replace')[:300]}")
    return result.stdout.decode(errors="replace").strip()


def cargo_metadata(root):
    text = (root / "Cargo.toml").read_text(encoding="utf-8")
    if tomllib is not None:
        package = tomllib.loads(text).get("package", {})
        return {key: package.get(key) for key in ("name", "version", "license", "repository", "homepage")}
    fields = {}
    for key in ("name", "version", "license", "repository", "homepage"):
        match = re.search(rf'^{key}\s*=\s*"([^"]*)"', text, re.M)
        fields[key] = match.group(1) if match else None
    return fields


def git(root, *argv):
    result = subprocess.run(["git", "-C", str(root), *argv],
                            capture_output=True, text=True, timeout=15)
    return result.stdout.strip() if result.returncode == 0 else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--source-root", type=Path,
                        default=Path(__file__).resolve().parent.parent)
    parser.add_argument("--candidate-revision",
                        help="full/partial git revision the candidate was built from (required for a formal manifest)")
    parser.add_argument("--strict", action="store_true",
                        help="fail on dirty/mismatched source provenance (metadata warnings are reported separately)")
    parser.add_argument("--json", type=Path, help="write the release manifest JSON here")
    args = parser.parse_args()
    root = args.source_root.resolve()
    failures, warnings, checks = [], [], []

    def record(name, ok, detail):
        checks.append({"name": name, "ok": ok, "detail": detail})
        if not ok:
            failures.append(f"{name}: {detail}")

    artifacts = {}
    for label, raw in (("reference", args.reference), ("candidate", args.candidate)):
        path = raw.resolve()
        if not path.is_file():
            record(f"{label} exists", False, str(path))
            continue
        record(f"{label} exists", True, str(path))
        if not os.access(path, os.X_OK):
            record(f"{label} executable", False, str(path))
        fmt, arch = detect_format(path)
        version = None
        try:
            version = run_version(path)
        except Exception as exc:  # version probe is a hard gate
            record(f"{label} --version", False, str(exc))
        artifacts[label] = {"path": str(path), "size_bytes": path.stat().st_size,
                            "sha256": sha256_file(path), "format": fmt,
                            "arch": arch, "version": version}

    metadata = cargo_metadata(root) if (root / "Cargo.toml").is_file() else {}
    if "reference" in artifacts:
        record("reference is Pi 1.0.0", artifacts["reference"]["version"] == EXPECTED_REFERENCE_VERSION,
               artifacts["reference"]["version"])
    cand = artifacts.get("candidate", {})
    if cand:
        record("candidate --version matches Cargo.toml", bool(cand["version"]) and cand["version"] == metadata.get("version"),
               f"binary {cand['version']} vs Cargo {metadata.get('version')}")
        if cand["version"] != EXPECTED_REFERENCE_VERSION:
            warnings.append(f"candidate --version {cand['version']} differs from Pi "
                            f"{EXPECTED_REFERENCE_VERSION} (project versioning; confirm intended)")
    native_fmt, native_arch = expected_native()
    if cand and native_fmt:
        native_ok = cand["format"].startswith(native_fmt) and cand["arch"] == native_arch
        record("candidate is a native artifact for this host", native_ok,
               f"{cand['format']} {cand['arch']} vs expected {native_fmt} {native_arch}")

    head = git(root, "rev-parse", "HEAD")
    dirty = git(root, "status", "--porcelain")
    resolved = git(root, "rev-parse", "--verify", f"{args.candidate_revision}^{{commit}}") \
        if args.candidate_revision else None
    provenance = {"source_root": str(root), "head": head,
                  "working_tree_dirty": bool(dirty),
                  "candidate_revision_input": args.candidate_revision,
                  "candidate_revision_resolved": resolved}
    if args.candidate_revision and resolved is None:
        record("candidate revision exists in source repo", False, args.candidate_revision)
    if args.strict:
        if not args.candidate_revision:
            failures.append("strict: --candidate-revision is required")
        if resolved and head and resolved != head:
            failures.append(f"strict: HEAD {head} != candidate revision {resolved}")
        if dirty:
            failures.append("strict: working tree is dirty")

    license_text = (root / "LICENSE").read_text(encoding="utf-8", errors="replace") \
        if (root / "LICENSE").is_file() else ""
    record("project LICENSE is MIT/dennisonbertram",
           "MIT License" in license_text and "dennisonbertram" in license_text, "LICENSE")
    for doc in ("README.md", "HANDOFF.md"):
        text = (root / doc).read_text(encoding="utf-8", errors="replace") if (root / doc).is_file() else ""
        record(f"{doc} credits Pi upstream", "Mario Zechner" in text and "Pi contributors" in text, doc)
    missing_notices = [p for p in UPSTREAM_NOTICES if not (root / p).is_file()]
    record("upstream license notices present", not missing_notices,
           "missing: " + ", ".join(missing_notices) if missing_notices else "all present")
    if not metadata.get("repository") and not metadata.get("homepage"):
        warnings.append("Cargo.toml has no repository/homepage field (pre-publish metadata gap)")

    workflow = root / ".github" / "workflows" / "platform-matrix.yml"
    workflow_text = workflow.read_text(encoding="utf-8", errors="replace") if workflow.is_file() else ""
    record("GitHub platform workflow present", workflow.is_file(), str(workflow))
    for needle, label in WORKFLOW_INVARIANTS:
        record(f"workflow: {label}", needle in workflow_text, needle)
    if "push:" in workflow_text:
        warnings.append("platform workflow also triggers on push; dispatch-only was the audited design")

    for harness in ("benchmarks/cli.py", "benchmarks/extended.py", "benchmarks/catalog.py",
                    "benchmarks/release.py"):
        path = root / harness
        try:
            ast.parse(path.read_text(encoding="utf-8"))
            record(f"harness parses: {harness}", True, harness)
        except Exception as exc:
            record(f"harness parses: {harness}", False, f"{harness}: {exc}")

    manifest = {"schema": 1, "reference_expected_version": EXPECTED_REFERENCE_VERSION,
                "host": {"platform": sys.platform, "machine": platform.machine()},
                "artifacts": artifacts, "cargo": metadata,
                "provenance": provenance, "checks": checks,
                "warnings": warnings, "failures": failures}
    if args.json:
        args.json.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        print(f"manifest: {args.json}")
    for check in checks:
        print(f"{'PASS' if check['ok'] else 'FAIL'}  {check['name']} — {check['detail']}")
    for label in ("reference", "candidate"):
        if label in artifacts:
            a = artifacts[label]
            print(f"{label}: {a['format']} {a['arch']} {a['size_bytes']} bytes "
                  f"sha256={a['sha256']} version={a['version']}")
    print(f"provenance: head={head} candidate_revision={resolved} dirty={bool(dirty)}")
    for warning in warnings:
        print(f"WARN  {warning}")
    for failure in failures:
        print(f"FAIL  {failure}")
    if failures:
        return 2 if args.strict and any(f.startswith("strict:") for f in failures) else 1
    print("release gate: PASS" + (" (with warnings)" if warnings else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())

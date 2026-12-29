#!/usr/bin/env python3
"""Run the pinned resource-loader suite through the native Rust regressions and
the public extension SDK on both hosts, then check the recorded dispositions.

The canonical S06c654b176 report names this file. It keeps the original
compare-vitest-rust.py regression run and adds the 50-literal SDK fixture, so a
pass requires the same titles and statuses from both binaries.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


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


SDK_EVIDENCE = "tests/reference/resource-loader-sdk.py::"
EXPECTED_PROVENANCE = {
    "exports": {
        "DefaultPackageManager": True,
        "DefaultResourceLoader": True,
        "ExtensionRunner": True,
        "SettingsManager": True,
        "createSyntheticSourceInfo": True,
        "loadProjectContextFiles": True,
    },
    "settingsManagerIsHostClass": True,
    "settingsManagerInstance": True,
    "packageManagerIsHostClass": True,
    "packageManagerInstance": True,
    "packageManagerSharesLoaderSettingsManager": True,
    "projectTrustedByDefault": True,
    "malformedManifestError": "SyntaxError",
    "syntheticSourceInfo": {
        "path": "/probe/file",
        "source": "custom",
        "scope": "temporary",
        "origin": "top-level",
    },
}


def fail(message):
    raise SystemExit(message)


def check_evidence(case):
    evidence = case["evidence"]
    if evidence.startswith(SDK_EVIDENCE):
        return
    for item in re.split(r";\s*", evidence):
        target = item.split("::", 1)[0]
        path = target.split(":", 1)[0]
        if not Path(path).is_file():
            fail(f"evidence file does not exist for {case['title']}: {target}")
        if "::" in item and target.endswith(".rs"):
            symbol = item.split("::", 1)[1].split("::")[-1]
            source = Path(path).read_text()
            if not re.search(rf"\bfn\s+{re.escape(symbol)}\b", source):
                fail(f"evidence symbol does not exist for {case['title']}: {item}")


def main():
    if len(sys.argv) != 7:
        fail(__doc__ + "\nusage: compare-resource-loader-suite.py <upstream> <report> "
             "<rust-tests> <rust-module> <official-pi> <rust-pi>")
    upstream, report_path, rust_tests, rust_module, pi, rust = sys.argv[1:7]
    report = json.loads(Path(report_path).read_text())
    cases = report["cases"]

    subprocess.run([
        sys.executable, "tests/reference/compare-vitest-rust.py",
        upstream, report_path, rust_tests, rust_module,
    ], check=True)

    with tempfile.TemporaryDirectory(prefix="rl-suite-sdk-") as directory:
        sdk_path = Path(directory) / "sdk.json"
        environment = dict(_inherited(), PI_RL_SDK_REPORT=str(sdk_path), PI_V100_SOURCE=upstream)
        subprocess.run([
            sys.executable, "tests/reference/resource-loader-sdk.py", pi, rust,
        ], env=environment, check=True)
        sdk = json.loads(sdk_path.read_text())

    expected = {case["sdk_fullName"] for case in cases}
    expected_titles = {case["title"] for case in cases}
    if len(cases) != 50 or len(expected) != 50 or len(expected_titles) != 50:
        fail("the canonical report does not contain 50 unique titles and full names")
    for host in ("pi", "rust"):
        tests = sdk[host]["tests"]
        names = {test["name"] for test in tests}
        statuses = {test["name"]: test["status"] for test in tests}
        if names != expected:
            fail(f"{host} SDK titles differ from S06c654b176:\n"
                 f"  missing: {sorted(expected - names)}\n"
                 f"  extra: {sorted(names - expected)}")
        if any(statuses[name] != "passed" for name in expected):
            fail(f"{host} SDK did not pass every case")
        if sdk[host]["provenance"] != EXPECTED_PROVENANCE:
            fail(f"{host} SDK provenance differs:\n{json.dumps(sdk[host]['provenance'], indent=2)}")

    if {test["name"] for test in sdk["pi"]["tests"]} != {test["name"] for test in sdk["rust"]["tests"]}:
        fail("official and Rust SDK test names differ")
    for case in cases:
        title = case["title"]
        if not case["fullName"].endswith(title) or not case["sdk_fullName"].endswith(title):
            fail(f"recorded full names do not end with the literal title: {title}")
        sdk_name = case["sdk_fullName"]
        sdk_evidence = case.get("sdk_evidence")
        if sdk_evidence != SDK_EVIDENCE + sdk_name:
            fail(f"missing exact SDK evidence for {title}")
        if case["status"] == "verified" and case["evidence"] == sdk_evidence:
            continue
        check_evidence(case)
        if case["status"] != "verified" and not case.get("reason"):
            fail(f"non-verified case has no reason: {title}")

    counts = {"verified": 0, "divergent": 0, "blocked": 0, "ts-only": 0}
    for case in cases:
        counts[case["status"]] += 1
    declared = report["summary"]["candidate"]
    if declared != counts:
        fail(f"declared candidate summary {declared} != actual {counts}")
    if counts["verified"] != 50:
        fail(f"only {counts['verified']}/50 resource-loader cases are verified")

    print(f"PASS resource-loader: native regressions + {len(expected)} SDK cases on official and Rust")
    return 0


if __name__ == "__main__":
    sys.exit(main())

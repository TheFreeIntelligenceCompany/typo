#!/usr/bin/env python3
"""Executable CLI-surface differential: official Pi vs Rust candidate.

Usage: python3 tests/reference/cli-surface-differential.py /path/to/pi /path/to/pi-port

Compares exit codes and stdout/stderr for deterministic CLI cases (version,
help, unknown option, invalid mode, auth help). Branding/version strings are
normalized (pi-port/0.1.0 vs pi/1.0.0) since the port's own versioning is a
documented observable difference. Exits 0 when all cases match.
"""
import os
import subprocess
import sys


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

CASES = [
    ["--version"],
    ["--help"],
    ["--bad-flag-xyz"],
    ["auth", "--help"],
    ["--mode", "bogus", "-p", "hi"],
    ["--mode", "yaml", "-p", "hi"],
]


def normalize(text: str) -> str:
    return (
        text.replace("pi-port", "pi")
        .replace("0.1.0", "VERSION")
        .replace("1.0.0", "VERSION")
        .replace("Rust coding assistant by dennisonbertram, based on Pi VERSION", "pi - AI coding assistant with read, bash, edit, write tools")
    )


def run(binary: str, args: list[str]) -> tuple[int, str, str]:
    env = dict(_inherited(), PI_CODING_AGENT_DIR="/tmp/b20-cli-diff-agent", PI_OFFLINE="1")
    p = subprocess.run([binary, *args], capture_output=True, text=True, env=env, timeout=30)
    return p.returncode, p.stdout, p.stderr


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    ref, cand = sys.argv[1], sys.argv[2]
    failures = 0
    for args in CASES:
        r = run(ref, args)
        c = run(cand, args)
        if args == ["--help"]:
            # Help bodies differ in wording/order by design (branding); compare
            # only exit code and that both print a Usage section.
            ok = r[0] == c[0] and "Usage" in r[1] and "Usage" in c[1] and r[2] == c[2]
        else:
            ok = (
                r[0] == c[0]
                and normalize(r[1]) == normalize(c[1])
                and normalize(r[2]) == normalize(c[2])
            )
        print(f"{'PASS' if ok else 'FAIL'} {args} ref_rc={r[0]} cand_rc={c[0]}")
        if not ok:
            failures += 1
            print(f"  ref out={r[1][:200]!r} err={r[2][:200]!r}")
            print(f"  cand out={c[1][:200]!r} err={c[2][:200]!r}")
    print(f"{len(CASES) - failures}/{len(CASES)} matched")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())

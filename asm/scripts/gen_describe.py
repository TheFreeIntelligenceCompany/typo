#!/usr/bin/env python3
"""Write src/agent_describe.json, the text of `typo --describe`, from the Rust executable.

Usage: gen_describe.py [path/to/typo]. The text is a data table: it is what
`describe_cli()` in ../src/lib.rs prints, and tests/test_agent.py fails when the two differ.
"""
import os
import subprocess
import sys
import tempfile

ASM = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
rust = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else f"{ASM}/../target/release/typo")
with tempfile.TemporaryDirectory() as home:
    done = subprocess.run([rust, "--describe"], capture_output=True, check=True, cwd=home,
                          env={"HOME": home, "PATH": os.environ["PATH"]}, stdin=subprocess.DEVNULL)
with open(f"{ASM}/src/agent_describe.json", "wb") as file:
    file.write(done.stdout)

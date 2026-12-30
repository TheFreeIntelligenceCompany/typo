#!/usr/bin/env python3
"""Size of the executable by part, against the budget in DESIGN.md: at most 256 KiB
without embedded data (section .embed: help, guides, the extension host)."""
import os
import subprocess
import sys

BUDGET = 256 * 1024
path = sys.argv[1]
total = os.path.getsize(path)
sections = {}
for line in subprocess.run(["readelf", "-SW", path], capture_output=True, text=True, check=True).stdout.splitlines():
    fields = line.replace("[ ", "[").split()
    if len(fields) > 6 and fields[0].startswith("[") and fields[1].startswith("."):
        sections[fields[1]] = (fields[2], int(fields[5], 16))
for name, (kind, size) in sections.items():
    print(f"{size:>9}  {name}{'  (memory only)' if kind == 'NOBITS' else ''}")
embedded = sections.get(".embed", ("", 0))[1]
print(f"{total:>9}  file")
print(f"{embedded:>9}  embedded data")
left = total - embedded
print(f"{left:>9}  file without embedded data; budget {BUDGET}: {'met' if left <= BUDGET else 'MISSED'}")

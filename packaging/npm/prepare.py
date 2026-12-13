#!/usr/bin/env python3
"""Point the npm package at a release.

    python3 packaging/npm/prepare.py VERSION path/to/SHA256SUMS.txt

Writes `free-typo-code/checksums.json`, sets the package version and copies LICENSE.
"""
import json
import shutil
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parent / "free-typo-code"


def main(version: str, sums: str) -> None:
    checksums = {}
    for line in Path(sums).read_text(encoding="utf-8").splitlines():
        digest, name = line.split()
        if name.startswith(f"typo-{version}-") and name.endswith((".tar.gz", ".zip")):
            checksums[name] = digest
    if not checksums:
        raise SystemExit(f"no archives for version {version} in {sums}")
    (PACKAGE / "checksums.json").write_text(json.dumps(checksums, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    manifest = json.loads((PACKAGE / "package.json").read_text(encoding="utf-8"))
    manifest["version"] = version
    (PACKAGE / "package.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    shutil.copy(PACKAGE.parents[2] / "LICENSE", PACKAGE / "LICENSE")
    print(f"prepared free-typo-code {version} with {len(checksums)} checksums")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    main(*sys.argv[1:])

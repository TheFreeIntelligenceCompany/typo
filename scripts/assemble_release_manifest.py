#!/usr/bin/env python3
"""Assemble an aggregate managed-release `manifest.json` and `SHA256SUMS.txt`
from per-target `typo-<version>-<target>.manifest.json` files produced by
`scripts/package_distribution.py`.

The output matches the exact schema consumed by `src/packages/managed_update.rs`:
  {
    "kind": "typo-managed-release",
    "schemaVersion": 1,
    "product": "typo",
    "version": "<semver>",
    "artifacts": {
      "<target>": {
        "version": "<semver>",
        "target": "<target>",
        "archive": "typo-<semver>-<target>.(tar.gz|zip)",
        "sha256": "<64-hex>",
        "sizeBytes": <int>,
        "binary": "bin/typo[.exe]",
        "stripComponents": 1
      }
    }
  }
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def assemble(dist_dir: Path, expected_version: str | None = None) -> tuple[dict, list[tuple[str, str]]]:
    manifest_paths = sorted(dist_dir.glob("typo-*.manifest.json"))
    if not manifest_paths:
        raise SystemExit(f"No per-target typo-*.manifest.json files found in {dist_dir}")

    version: str | None = expected_version
    artifacts: dict[str, dict] = {}
    checksums: list[tuple[str, str]] = []

    for mp in manifest_paths:
        data = json.loads(mp.read_text(encoding="utf-8"))
        item_version = str(data.get("version", "")).strip()
        target = str(data.get("target", "")).strip()
        archive = str(data.get("archive", "")).strip()
        digest = str(data.get("sha256", "")).strip().lower()
        binary = str(data.get("binary", "")).strip()
        size_bytes = data.get("size_bytes")

        if not (item_version and target and archive and digest and binary):
            raise SystemExit(f"Incomplete per-target manifest: {mp}")
        if len(digest) != 64 or any(c not in "0123456789abcdef" for c in digest):
            raise SystemExit(f"Invalid sha256 in {mp}: {digest!r}")

        if version is None:
            version = item_version
        elif item_version != version:
            raise SystemExit(
                f"Version mismatch in {mp}: found {item_version}, expected {version}"
            )

        archive_path = dist_dir / archive
        if not archive_path.is_file():
            raise SystemExit(f"Archive referenced by {mp} is missing: {archive_path}")
        actual_digest = sha256_file(archive_path)
        if actual_digest != digest:
            raise SystemExit(
                f"SHA-256 mismatch for {archive_path}: manifest={digest}, actual={actual_digest}"
            )
        actual_size = archive_path.stat().st_size
        if size_bytes is not None and int(size_bytes) != actual_size:
            raise SystemExit(
                f"Size mismatch for {archive_path}: manifest={size_bytes}, actual={actual_size}"
            )

        if target in artifacts:
            raise SystemExit(f"Duplicate target {target!r} in {dist_dir}")

        artifacts[target] = {
            "version": item_version,
            "target": target,
            "archive": archive,
            "sha256": actual_digest,
            "sizeBytes": actual_size,
            "binary": binary,
            "stripComponents": 1,
        }
        checksums.append((actual_digest, archive))

    assert version is not None
    aggregate = {
        "kind": "typo-managed-release",
        "schemaVersion": 1,
        "product": "typo",
        "version": version,
        "artifacts": dict(sorted(artifacts.items())),
    }
    return aggregate, sorted(checksums, key=lambda pair: pair[1])


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--dist-dir", type=Path, required=True, help="Directory holding dist archives and *.manifest.json")
    ap.add_argument("--version", default=None, help="Optional expected semver version")
    ap.add_argument("--out-manifest", type=Path, default=None, help="Output aggregate manifest path (default: <dist-dir>/manifest.json)")
    ap.add_argument("--out-checksums", type=Path, default=None, help="Output checksums path (default: <dist-dir>/SHA256SUMS.txt)")
    args = ap.parse_args()

    dist_dir = args.dist_dir.resolve()
    aggregate, checksums = assemble(dist_dir, args.version)

    out_manifest = args.out_manifest or (dist_dir / "manifest.json")
    out_checksums = args.out_checksums or (dist_dir / "SHA256SUMS.txt")

    out_manifest.write_text(json.dumps(aggregate, indent=2) + "\n", encoding="utf-8")
    manifest_sha = sha256_file(out_manifest)
    lines = [f"{digest}  {name}" for digest, name in checksums]
    lines.append(f"{manifest_sha}  {out_manifest.name}")
    out_checksums.write_text("\n".join(lines) + "\n", encoding="utf-8")

    print(
        f"assembled {out_manifest} (version={aggregate['version']}, "
        f"targets={', '.join(aggregate['artifacts'].keys())})"
    )


if __name__ == "__main__":
    main()

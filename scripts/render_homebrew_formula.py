#!/usr/bin/env python3
"""Render a Homebrew Formula (`Formula/typo-code.rb`) from an assembled release `manifest.json`.

Usage:
  python3 scripts/render_homebrew_formula.py \
    --manifest dist/manifest.json \
    --out dist/typo-code.rb
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

DEFAULT_REPO = "https://github.com/TheFreeIntelligenceCompany/typo"


def pick_artifact(artifacts: dict[str, dict], candidates: list[str]) -> dict | None:
    for target in candidates:
        if target in artifacts:
            return artifacts[target]
    return None


def render_formula(manifest: dict, repo_url: str = DEFAULT_REPO) -> str:
    version = str(manifest.get("version", "")).strip()
    artifacts = manifest.get("artifacts")
    if not version or not isinstance(artifacts, dict):
        raise SystemExit("manifest.json must contain non-empty 'version' and 'artifacts' object")

    repo_url = repo_url.rstrip("/")
    base = f"{repo_url}/releases/download/freepi-v{version}"

    mac_arm = pick_artifact(artifacts, ["aarch64-apple-darwin"])
    mac_intel = pick_artifact(artifacts, ["x86_64-apple-darwin"])
    # The musl builds start on every Linux; the gnu ones need a recent glibc.
    linux_arm = pick_artifact(artifacts, ["aarch64-unknown-linux-musl", "aarch64-unknown-linux-gnu"])
    linux_x64 = pick_artifact(artifacts, ["x86_64-unknown-linux-musl", "x86_64-unknown-linux-gnu"])

    if not any([mac_arm, mac_intel, linux_arm, linux_x64]):
        raise SystemExit("manifest.json has no macOS or Linux artifacts for Homebrew")

    lines = [
        "class FreeTypoCode < Formula",
        '  desc "Fast, standalone Rust coding-agent harness with FreePi built in (Pi 1.0.0 compatible)"',
        '  homepage "https://freepi.ai/typo"',
        f'  version "{version}"',
        '  license "MIT"',
        "",
    ]

    if mac_arm or mac_intel:
        lines.append("  on_macos do")
        if mac_arm:
            lines.extend([
                "    on_arm do",
                f'      url "{base}/{mac_arm["archive"]}"',
                f'      sha256 "{mac_arm["sha256"]}"',
                "    end",
            ])
        if mac_intel:
            lines.extend([
                "    on_intel do",
                f'      url "{base}/{mac_intel["archive"]}"',
                f'      sha256 "{mac_intel["sha256"]}"',
                "    end",
            ])
        lines.append("  end")
        lines.append("")

    if linux_arm or linux_x64:
        lines.append("  on_linux do")
        if linux_arm:
            lines.extend([
                "    on_arm do",
                f'      url "{base}/{linux_arm["archive"]}"',
                f'      sha256 "{linux_arm["sha256"]}"',
                "    end",
            ])
        if linux_x64:
            lines.extend([
                "    on_intel do",
                f'      url "{base}/{linux_x64["archive"]}"',
                f'      sha256 "{linux_x64["sha256"]}"',
                "    end",
            ])
        lines.append("  end")
        lines.append("")

    lines.extend([
        "  def install",
        '    libexec.install Dir["*"]',
        '    bin.install_symlink libexec/"bin/typo"',
        "  end",
        "",
        "  test do",
        '    assert_equal version.to_s, shell_output("#{bin}/typo --version").strip',
        "  end",
        "end",
        "",
    ])
    return "\n".join(lines)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--manifest", type=Path, required=True, help="Path to aggregate manifest.json")
    ap.add_argument("--out", type=Path, required=True, help="Output Ruby formula path (e.g. Formula/typo-code.rb)")
    ap.add_argument("--repo-url", default=DEFAULT_REPO, help="GitHub repository URL")
    args = ap.parse_args()

    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    formula = render_formula(manifest, args.repo_url)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(formula, encoding="utf-8")
    print(f"rendered Homebrew formula: {args.out} (version={manifest['version']})")


if __name__ == "__main__":
    main()

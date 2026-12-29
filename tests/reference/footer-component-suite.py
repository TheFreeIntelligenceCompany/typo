#!/usr/bin/env python3
"""Run the pinned footer assertions through each CLI's public extension SDK."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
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

SUITE = "packages/coding-agent/test/footer-width.test.ts"
ENTRY = "footer::tests::abbreviates_only_descendants_of_home"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"


def run_host(binary, extension, titles):
    with tempfile.TemporaryDirectory(prefix="pi-test-footer-") as name:
        root = Path(name)
        script = root / "footer.ts"
        script.write_text(extension)
        result = root / "results.json"
        env = dict(_inherited(), HOME=name, USERPROFILE=name, PI_CODING_AGENT_DIR=str(root / "agent"),
                   PI_OFFLINE="1", NO_COLOR="1", PI_TEST_FOOTER=str(result))
        process = subprocess.run(
            [binary, "--mode", "rpc", "--offline", "--no-session", "--no-tools", "--no-context-files",
             "--no-extensions", "--no-skills", "--no-themes", "-e", script],
            input="", text=True, cwd=root, env=env, capture_output=True, timeout=45,
        )
        if process.returncode or not result.exists():
            raise RuntimeError(f"{binary}: {process.returncode}\n{process.stdout[-3000:]}\n{process.stderr[-3000:]}")
        observed = json.loads(result.read_text())
        if [case["title"] for case in observed] != titles or any(case.get("error") for case in observed):
            raise AssertionError(observed)
        print(f"{binary}: {len(titles)} public FooterComponent cases passed", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("upstream", "pi", "rust", "rust-tests"):
        parser.add_argument("--" + flag, type=lambda value: Path(value).resolve(strict=True), required=True)
    args = parser.parse_args()
    upstream = args.upstream
    source = subprocess.check_output(["git", "-C", upstream, "show", f"{PIN}:{SUITE}"], text=True)
    if (upstream / SUITE).read_text() != source:
        raise ValueError("Footer suite differs from the pinned source")
    subprocess.run(["node", upstream / "node_modules/vitest/vitest.mjs", "run", "test/footer-width.test.ts",
                    "--maxWorkers=1"], cwd=upstream / "packages/coding-agent", check=True)
    # formatCwdForFooter is private. Its sibling, home, and descendant assertions run
    # through the native implementation, while the nine component bodies use each SDK.
    result = subprocess.check_output([args.rust_tests, "--exact", ENTRY], text=True)
    if "1 passed; 0 failed" not in result:
        raise AssertionError(result)
    fixture = source[source.index("type AssistantUsage"):source.index('describe("formatCwdForFooter"')]
    component = source[source.index('describe("FooterComponent width handling"'):]
    # Each CLI has already initialized its theme by session_start.
    component = component.replace("\tbeforeAll(() => {\n\t\tinitTheme(undefined, false);\n\t});", "")
    titles = re.findall(r'^\s*it\("([^"]+)"', component, re.M)
    if len(titles) != 9:
        raise ValueError(titles)
    extension = """
import {visibleWidth} from "@earendil-works/pi-tui";
import {FooterComponent} from "@earendil-works/pi-coding-agent";
import {writeFileSync} from "node:fs";
import {expect} from EXPECT;
import {stripAnsi} from ANSI;
const cases = [];
function describe(name, body) { body(); }
function it(title, body) { cases.push({title, body}); }
""".replace("EXPECT", json.dumps((upstream / "node_modules/vitest/dist/index.js").as_uri())).replace(
        "ANSI", json.dumps((upstream / "packages/coding-agent/src/utils/ansi.ts").as_uri()))
    extension += fixture + component + """
export default pi => pi.on("session_start", (_, ctx) => {
    const results = cases.map(({title, body}) => {
        try { body(); return {title}; }
        catch (error) { return {title, error: String(error)}; }
    });
    writeFileSync(process.env.PI_TEST_FOOTER, JSON.stringify(results));
    ctx.shutdown();
});
"""
    for binary in (args.pi, args.rust):
        run_host(binary, extension, titles)


if __name__ == "__main__":
    main()

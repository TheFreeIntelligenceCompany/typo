#!/usr/bin/env python3
"""Run the two pinned OpenRouter tool-image cases against the actual model."""
import argparse
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
suite = runpy.run_path(str(HERE / "image-tool-result-suite.py"))
GROUP = "OpenRouter Provider (glm-4.5v)"
CASES = [
    ("should handle tool result with only image", "handleToolWithImageResult"),
    ("should handle tool result with text and image", "handleToolWithTextAndImageResult"),
]


def oracle(upstream, env, root):
    output = root / "oracle.json"
    command = ["node", upstream / "node_modules/vitest/vitest.mjs", "run",
               "test/image-tool-result.test.ts", "-t", "OpenRouter Provider",
               "--reporter=json", "--outputFile=" + str(output)]
    result = subprocess.run(command, cwd=upstream / "packages/ai", env=env,
                            capture_output=True, timeout=310)
    passed = []
    if output.exists():
        for file in json.loads(output.read_text())["testResults"]:
            passed.extend(row["title"] for row in file["assertionResults"]
                          if GROUP in row["fullName"] and row["status"] == "passed")
    if result.returncode or passed != [title for title, _ in CASES]:
        raise RuntimeError(f"pinned Vitest passed {passed}")
    return passed


def run_host(binary, upstream, env, source):
    with tempfile.TemporaryDirectory(prefix="pi-tool-vision-host-") as raw:
        root = Path(raw)
        package = upstream / "packages/ai"
        urls = json.loads(subprocess.check_output([
            "node", "--input-type=module", "-e",
            "console.log(JSON.stringify(['typebox','vitest'].map(s => import.meta.resolve(s))))",
        ], cwd=package, text=True))
        helpers = source[source.index("async function handleToolWithImageResult"):
                         source.index('describe("Tool Results with Images"')]
        header = f"""
import {{readFileSync, writeFileSync}} from "node:fs";
import {{join}} from "node:path";
import {{complete, getModel}} from "@earendil-works/pi-ai";
const {{Type}} = await import({json.dumps(urls[0])});
const {{expect}} = await import({json.dumps(urls[1])});
const __dirname = {json.dumps(str(package / "test"))};
"""
        extension = root / "probe.mjs"
        result_file = root / "result.json"
        model = 'const model = getModel("openrouter", "z-ai/glm-4.5v");'
        result = {}
        original_helpers = suite["transform_suite"](helpers)
        for title, helper in CASES:
            result_file.unlink(missing_ok=True)
            extension.write_text(header + original_helpers + "\n" + model + f"""
expect(model.input).toContain("image");
const before = expect.getState().assertionCalls;
try {{
    await {helper}(model);
    const assertions = expect.getState().assertionCalls - before;
    writeFileSync("result.json", JSON.stringify({{assertions}}));
}} catch (error) {{
    writeFileSync("result.json", JSON.stringify({{failed:true, message:String(error.message).slice(0,300)}}));
}}
export default function() {{}}
""")
            proc = subprocess.run(
                [binary, "--offline", "--no-session", "-ne", "-e", extension, "--mode", "rpc"],
                cwd=root, env=dict(env, HOME=raw, PI_CODING_AGENT_DIR=str(root / "agent")),
                input='{"type":"get_state","id":"done"}\n', capture_output=True, text=True, timeout=100)
            row = json.loads(result_file.read_text()) if result_file.exists() else {}
            required = 9 if helper == "handleToolWithTextAndImageResult" else 8
            if proc.returncode or row.get("assertions") != required:
                detail = row.get("message", f"expected {required} assertions, observed {row.get('assertions')}")
                raise RuntimeError(f"{binary.name}: {title}: " + detail.replace(env["OPENROUTER_API_KEY"], "[redacted]"))
            result[title] = row["assertions"]
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("upstream", "pi", "rust"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    upstream = args.upstream.resolve()
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != suite["PIN"]:
        raise ValueError("expected the pinned Pi checkout")
    if not os.environ.get("OPENROUTER_API_KEY"):
        parser.error("OPENROUTER_API_KEY is required for live model requests")
    source = (upstream / suite["SUITE"]).read_text()
    with tempfile.TemporaryDirectory(prefix="pi-tool-vision-") as home:
        env = {"PATH": os.environ["PATH"], "OPENROUTER_API_KEY": os.environ["OPENROUTER_API_KEY"],
               "HOME": home, "PI_SKIP_VERSION_CHECK": "1", "NO_COLOR": "1"}
        report = {"upstream": revision, "model": "openrouter/z-ai/glm-4.5v",
                  "oracle": oracle(upstream, env, Path(home))}
        for name in ("pi", "rust"):
            report[name] = run_host(getattr(args, name).resolve(), upstream, env, source)
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()

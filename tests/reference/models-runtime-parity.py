#!/usr/bin/env python3
"""Run Pi 1.0.0's model runtime assertions through the extension SDK of each binary."""
import argparse
import json
from pathlib import Path
import runpy
import subprocess

from reconcile_upstream_cases import extract_cases, PI_REVISION

HERE = Path(__file__).resolve().parent
SUITE = "packages/ai/test/models-runtime.test.ts"
REPORT = HERE / "upstream-suites/S0083a13919.json"
sdk = runpy.run_path(str(HERE / "agent-sdk-suite.py"))

REGISTER = """
import {appendFileSync, writeFileSync} from "node:fs";
import * as root from "@earendil-works/pi-ai";
import * as compat from "@earendil-works/pi-ai/compat";
for (const name of ["createModels", "createProvider", "ModelsError", "InMemoryCredentialStore", "InMemoryModelsStore",
    "EventStream", "AssistantMessageEventStream", "createAssistantMessageEventStream", "lazyStream", "lazyApi"]) {
    expect(typeof root[name]).toBe("function");
    expect(compat[name]).toBe(root[name]);
}
{
    const model = {provider:"missing", id:"missing", api:"none"};
    const context = {messages:[]};
    const missing = root.createModels().stream(model, context);
    expect(missing).toBeInstanceOf(root.EventStream);
    expect(missing.constructor).toBe(root.AssistantMessageEventStream);
    expect((await missing.result()).stopReason).toBe("error");

    const inner = compat.createAssistantMessageEventStream();
    const message = {stopReason:"stop"};
    const event = {type:"done", reason:"stop", message};
    inner.push(event);
    inner.end();
    const api = root.lazyApi(async () => ({streamSimple: () => inner}));
    expect(api.fetchDeferred).toBeUndefined();
    const outer = api.streamSimple(model, context);
    expect(outer.constructor).toBe(inner.constructor);
    const events = [];
    for await (const value of outer) events.push(value);
    expect(events).toHaveLength(1);
    expect(events[0]).toBe(event);
    expect(await outer.result()).toBe(message);

    const failed = root.lazyStream(model, async () => { throw Error("setup failed"); });
    expect(failed.constructor).toBe(root.AssistantMessageEventStream);
    const failure = await failed.result();
    expect(failure.errorMessage).toBe("setup failed");
    for await (const value of failed) expect(value.error).toBe(failure);
}
const cases = [];
const describe = (_name, callback) => callback();
const it = (title, body) => cases.push([title, body, title]);
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", type=Path, required=True)
    parser.add_argument("--pi", type=Path, required=True)
    parser.add_argument("--rust", type=Path, required=True)
    parser.add_argument("--write-report", action="store_true")
    args = parser.parse_args()
    upstream = args.upstream.resolve(strict=True)
    source = upstream / SUITE
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != PI_REVISION:
        raise SystemExit(f"Unexpected Pi revision {revision}")
    subprocess.run(["git", "-C", upstream, "diff", "--exit-code", "HEAD", "--", SUITE], check=True)
    inventory = extract_cases(source)
    titles = [title for title, _ in inventory]
    oracle = sdk["oracle"](upstream, source)
    if not titles or [row["title"] for row in oracle] != titles or any(row["status"] != "passed" for row in oracle):
        raise SystemExit("Unmodified Vitest results differ from the literal source inventory")

    # Strip types before remapping the suite's implementation imports to the public SDK.
    original = sdk["strip_types"](source.read_text())
    matcher = (upstream / "node_modules/vitest/dist/index.js").resolve(strict=True).as_uri()
    original = original.replace('import { describe, expect, it, vi } from "vitest";',
                                'import { expect, vi } from ' + json.dumps(matcher) + ';')
    for module in ["auth/credential-store", "models", "models-store", "utils/event-stream"]:
        name = f'"../src/{module}.ts"'
        if original.count(name) != 1:
            raise SystemExit(f"Unexpected import for {name}")
        original = original.replace(name, '"@earendil-works/pi-ai"')
    extension = REGISTER + original + sdk["EXECUTE"]
    for label, binary in [("Pi", args.pi), ("Rust", args.rust)]:
        rows, _ = sdk["execute"](binary, extension, 120)
        if [row["title"] for row in rows] != titles:
            raise SystemExit(f"{label} executed a different set or order of tests")
        failed = [(row["title"], row.get("error")) for row in rows if not row["passed"]]
        if failed:
            raise SystemExit(f"{label} assertion failures: {failed}")
        print(f"{label}: {len(rows)}/{len(titles)} passed", flush=True)

    argv = ["{python}", "tests/reference/models-runtime-parity.py", "--upstream", "{upstream}",
            "--pi", "{pi}", "--rust", "{rust}"]
    report = {"suite": SUITE, "pin": revision, "argv": argv, "command": " ".join(argv),
              "cases": [{"line": line, "title": title, "status": "verified",
                         "evidence": "tests/reference/models-runtime-parity.py::main"} for title, line in inventory]}
    if args.write_report:
        REPORT.write_text(json.dumps(report, indent=2) + "\n")
    elif report != json.loads(REPORT.read_text()):
        raise SystemExit("Model runtime inventory changed")


if __name__ == "__main__":
    main()

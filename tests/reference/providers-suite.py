#!/usr/bin/env python3
"""Run the pinned `packages/ai/test/providers.test.ts` against both extension hosts.

The test file is executed as written: Vitest's real `expect` is imported from the
pinned checkout, and only the implementation imports are remapped to the public
package entrypoints each host exposes. `../src/providers/all.ts` becomes
`@earendil-works/pi-ai/providers/all`, `../src/compat.ts` becomes
`.../compat`, and the rest of `../src/*` becomes the root entrypoint.

Pi 1.0.0 exposes each individual provider factory (`anthropicProvider`,
`amazonBedrockProvider`, `cloudflareAIGatewayProvider`,
`cloudflareWorkersAIProvider`, `googleVertexProvider`) from its own subpath
module, which is not a virtual module in either extension surface. Those five
imports therefore bind to the same provider objects through the public catalog,
`builtinProviders()`, in both hosts. The port's catalog constructs its
providers with the same `builtin-catalog.mjs` implementations, so this is the
real provider object, not a substitute function.

Usage: python3 tests/reference/providers-suite.py --upstream BUILT_PI \\
           --pi PI_BINARY --rust RUST_BINARY [--write-report] \\
           [--observations OUT.json]
"""
import argparse
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import tempfile
import time

from reconcile_upstream_cases import extract_cases, PI_REVISION

HERE = Path(__file__).resolve().parent
SUITE = "packages/ai/test/providers.test.ts"
REPORT = HERE / "upstream-suites" / "DF34-providers-suite-replay.json"
EVIDENCE = "tests/reference/providers-suite.py::main"
ROOT = "@earendil-works/pi-ai"
MODULES = {
    "api/lazy": ROOT,
    "auth/helpers": ROOT,
    "compat": ROOT + "/compat",
    "models": ROOT,
    "models-store": ROOT,
    "providers/all": ROOT + "/providers/all",
    "providers/faux": ROOT,
    "utils/event-stream": ROOT,
    "utils/transcript": ROOT,
}
# Provider subpaths that Pi 1.0.0 exports but neither extension surface exposes.
CATALOG_PROVIDERS = {
    "amazon-bedrock": "amazonBedrockProvider",
    "anthropic": "anthropicProvider",
    "cloudflare-ai-gateway": "cloudflareAIGatewayProvider",
    "cloudflare-workers-ai": "cloudflareWorkersAIProvider",
    "google-vertex": "googleVertexProvider",
}
sdk = runpy.run_path(str(HERE / "agent-sdk-suite.py"))

# Names the suite imports from the root entrypoint, all of which Pi re-exports
# from `compat` as the same function objects.
IDENTITY = """
import * as sdkRoot from "@earendil-works/pi-ai";
import * as sdkCompat from "@earendil-works/pi-ai/compat";
import * as sdkCatalog from "@earendil-works/pi-ai/providers/all";

for (const name of ["lazyApi", "envApiKeyAuth", "createModels", "createProvider",
    "getSupportedThinkingLevels", "InMemoryModelsStore", "AssistantMessageEventStream",
    "normalizeContext", "fauxAssistantMessage", "fauxProvider"]) {
    expect(typeof sdkRoot[name]).toBe("function");
    expect(sdkCompat[name]).toBe(sdkRoot[name]);
}
// `compat` additionally re-exports the deprecated static catalog reads.
expect(sdkCompat.getModel).toBe(sdkCatalog.getBuiltinModel);
expect(sdkCompat.getModels).toBe(sdkCatalog.getBuiltinModels);

const sdkCatalogProviders = sdkCatalog.builtinProviders();
const __providerFromCatalog = id => {
    const matches = sdkCatalogProviders.filter(provider => provider.id === id);
    if (matches.length !== 1) throw new Error(`expected one built-in provider ${id}, found ${matches.length}`);
    return matches[0];
};
"""

REGISTER = """
import {appendFileSync, writeFileSync} from "node:fs";
const cases = [];
const scopes = [[]];
const afterEach = callback => scopes.at(-1).push(callback);
const describe = (_name, callback) => {
    scopes.push([]);
    try { callback(); } finally { scopes.pop(); }
};
const it = (title, body) => {
    const enclosing = [...scopes].reverse();
    cases.push([title, async () => {
        try { await body(); }
        finally {
            for (const scope of enclosing) for (const cleanup of [...scope].reverse()) await cleanup();
        }
    }, title]);
};
const test = it;
it.skip = () => {};
describe.skip = () => {};
"""


def extension_source(source, upstream):
    original = sdk["strip_types"](source.read_text())
    matcher = (upstream / "node_modules/vitest/dist/index.js").resolve(strict=True).as_uri()
    vitest = re.compile(r'import \{ ([a-zA-Z, ]+) \} from "vitest";')
    match = vitest.search(original)
    if not match or original.count('from "vitest"') != 1:
        raise SystemExit(f"Unexpected Vitest imports in {SUITE}")
    names = set(match[1].split(", "))
    if "expect" not in names or names - {"afterEach", "describe", "it", "test", "expect", "vi"}:
        raise SystemExit(f"Unsupported Vitest declarations in {SUITE}: {names}")
    matchers = ", ".join(sorted(names & {"expect", "vi"}))
    original = vitest.sub('import {' + matchers + '} from ' + json.dumps(matcher) + ';', original)

    def catalog_import(match):
        imported = [name.strip() for name in match[1].split(",") if name.strip()]
        provider_id = match[2]
        if provider_id not in CATALOG_PROVIDERS:
            return f'import {{{match[1]}}} from {json.dumps(MODULES["providers/" + provider_id])};\n'
        factory = CATALOG_PROVIDERS[provider_id]
        if imported != [factory]:
            raise SystemExit(f"Unexpected provider import from {provider_id}: {imported}")
        return f'const {factory} = () => __providerFromCatalog({json.dumps(provider_id)});\n'

    original = re.sub(r'import \{([^}]*)\} from "\.\./src/providers/([\w-]+)\.ts";\n', catalog_import, original)

    def public_module(match):
        return "from " + json.dumps(MODULES[match[1]])

    original = re.sub(r'from "\.\./src/([\w/-]+)\.ts"', public_module, original)
    if "../src/" in original:
        unexpected = sorted(set(re.findall(r'"\.\./src/[\w/-]+\.ts"', original)))
        raise SystemExit(f"Unmapped suite import(s): {unexpected}")
    return REGISTER + IDENTITY + original + sdk["EXECUTE"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", type=Path, required=True, help="built pinned Pi checkout")
    parser.add_argument("--pi", type=Path, required=True, help="official Pi 1.0.0 executable")
    parser.add_argument("--rust", type=Path, required=True, help="built Rust pi-port executable")
    parser.add_argument("--write-report", action="store_true")
    parser.add_argument("--observations", type=Path, help="write raw per-host rows here")
    parser.add_argument("--timeout", type=int, default=180)
    args = parser.parse_args()

    started = time.monotonic()
    upstream = args.upstream.resolve(strict=True)
    source = upstream / SUITE
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != PI_REVISION:
        raise SystemExit(f"Unexpected Pi revision {revision}")
    subprocess.run(["git", "-C", upstream, "diff", "--exit-code", "HEAD", "--", SUITE], check=True)
    inventory = extract_cases(source)
    titles = [title for title, _ in inventory]

    with tempfile.TemporaryDirectory(prefix="pi-providers-vitest-") as home:
        oracle = sdk["oracle"](upstream, source, env={"PATH": os.environ["PATH"], "HOME": home})
    if not titles or [row["title"] for row in oracle] != titles or any(row["status"] != "passed" for row in oracle):
        raise SystemExit("Unmodified Vitest results differ from the literal source inventory")

    extension = extension_source(source, upstream)
    rows_by_host = {}
    for label, binary in [("Pi", args.pi), ("Rust", args.rust)]:
        rows, _ = sdk["execute"](binary, extension, args.timeout)
        if [row["title"] for row in rows] != titles:
            raise SystemExit(f"{label} executed a different set or order of tests")
        rows_by_host[label] = rows
        failed = [(row["title"], row.get("error")) for row in rows if not row["passed"]]
        if failed:
            for title, error in failed:
                print(f"{label} FAILED: {title}\n{error}\n", flush=True)
        else:
            print(f"{label}: {len(rows)}/{len(titles)} passed", flush=True)

    if args.observations:
        args.observations.write_text(json.dumps(rows_by_host, indent=2) + "\n")

    failures = {}
    for label, rows in rows_by_host.items():
        for row in rows:
            if not row["passed"]:
                failures.setdefault(row["title"], {})[label] = row.get("error", "").splitlines()[0]
    cases = []
    for title, line in inventory:
        case = {"line": line, "title": title}
        if title in failures:
            case.update(status="divergent", evidence=EVIDENCE,
                        reason="; ".join(f"{host}: {error}" for host, error in failures[title].items()))
        else:
            case.update(status="verified", evidence=EVIDENCE)
        cases.append(case)
    report = {
        "suite": SUITE,
        "pin": revision,
        "seconds": round(time.monotonic() - started, 3),
        "argv": ["{python}", "tests/reference/providers-suite.py", "--upstream", "{upstream}",
                 "--pi", "{pi}", "--rust", "{rust}"],
        "cases": cases,
        "generated_cases": [],
    }
    report["command"] = " ".join(report["argv"])
    if args.write_report:
        REPORT.write_text(json.dumps(report, indent=2) + "\n")
    elif {key: value for key, value in report.items() if key != "seconds"} != {
            key: value for key, value in json.loads(REPORT.read_text()).items() if key != "seconds"}:
        raise SystemExit("Pinned suite inventory or per-case results changed; regenerate the report")
    if failures:
        raise SystemExit(f"{sum(len(v) for v in failures.values())} failing host/case pairs")
    print(f"{len(cases)}/{len(cases)} cases verified", flush=True)


if __name__ == "__main__":
    main()

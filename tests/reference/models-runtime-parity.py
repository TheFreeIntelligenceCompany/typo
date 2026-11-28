#!/usr/bin/env python3
"""Run pinned Pi AI suites against the public SDK of both extension hosts."""
import argparse
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import tempfile

from reconcile_upstream_cases import extract_cases, PI_REVISION

HERE = Path(__file__).resolve().parent
SUITES = {
    "cloudflare-workers-ai-system-one": "S8e75bb6ff9",
    "typesafe-system-one": "S8a720fd706",
    "fetch-option": "S38fe27a393",
    "sampling-options": "S79d734f442",
    "classifier-models": "S66c9026129",
    "mistral-http-transport": "Scf7c01360b",
    "openai-responses-chatgpt-sign-in": "S5b68cd4bcd",
    "openai-responses-usage-limit": "Sd0fdbde8f8",
    "mistral-raw-stop-reason": "Sadb6cc2768",
    "models-runtime": "S0083a13919",
    "anthropic-mid-conversation-effort": "S2985454158",
    "images-models": "S32214ed5e3",
    "transcript-tool-changes": "S766ef22065",
    "anthropic-adaptive-thinking-models": "S2dbf17b8c5",
    "anthropic-temperature-compat": "S931f92bea0",
    "anthropic-force-adaptive-thinking": "S29acf8c09a",
    "anthropic-thinking-disable": "S7c41a9b2e",
    "env-api-keys": "S99a6d2ac92",
    "compat-env": "S2467507f83",
    "together-models": "S3406ba6b67",
    "event-stream": "S5e2ef690a9",
    "system-message-replay": "S1db1fbf501",
    "text": "S978d807f9b",
    "validation": "S666b8a56c5",
    "zai-coding-plan-models": "S4a2c98d4ef",
}
ROOT = "@earendil-works/pi-ai"
MODULES = {
    "auth/credential-store": ROOT, "models": ROOT, "models-store": ROOT, "index": ROOT,
    "utils/event-stream": ROOT, "utils/text": ROOT, "utils/transcript": ROOT, "utils/validation": ROOT,
    "env-api-keys": ROOT + "/compat", "compat": ROOT + "/compat", "providers/all": ROOT + "/providers/all",
}
# The standalone Pi executable and its Node/Vitest source disagree on this case.
VALIDATION_LIMIT = "still validates when Function constructor is unavailable"
sdk = runpy.run_path(str(HERE / "agent-sdk-suite.py"))

STREAM_IDENTITY = """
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
"""

MISTRAL_PAYLOAD_MUTATION = """
{
    const model = getModel("mistral", "mistral-large-latest");
    let sentBody;
    await streamMistral(model, normalizeContext({messages:[{role:"user", content:"hi", timestamp:0}]}), {
        apiKey:"test",
        onPayload(payload) { payload.topP = 0.625; },
        fetch:async (_url, init) => {
            sentBody = JSON.parse(init.body);
            return new Response("test complete", {status:400});
        },
    }).result();
    expect(sentBody.top_p).toBe(0.625);
    expect(sentBody).not.toHaveProperty("topP");
}
"""

IMAGE_REGISTRY = """
import * as rootImageSdk from "@earendil-works/pi-ai";
import * as imageSdk from "@earendil-works/pi-ai/compat";
{
    for (const key of ["registerImagesApiProvider", "getImagesApiProvider", "generateImages",
            "generateImagesOpenRouter", "registerBuiltInImagesApiProviders"]) {
        expect(rootImageSdk[key]).toBe(imageSdk[key]);
        expect(typeof imageSdk[key]).toBe("function");
    }
    const api = "test-extension-image-provider";
    const model = {api};
    const context = {};
    const options = {};
    const result = {};
    imageSdk.registerImagesApiProvider({api, generateImages:(m, c, o) => {
        expect(m).toBe(model); expect(c).toBe(context); expect(o).toBe(options);
        return Promise.resolve(result);
    }}, "extension");
    const provider = imageSdk.getImagesApiProvider(api);
    expect(provider.api).toBe(api);
    expect(await imageSdk.generateImages(model, context, options)).toBe(result);
    expect(() => provider.generateImages({api:"else"}, context, options)).toThrow("Mismatched api: else expected " + api);
    expect(imageSdk.getImagesApiProvider("missing")).toBeUndefined();
    await expect(imageSdk.generateImages({api:"missing"}, context)).rejects.toThrow("No API provider registered for api: missing");
    const oldBuiltin = imageSdk.getImagesApiProvider("openrouter-images");
    imageSdk.registerBuiltInImagesApiProviders();
    expect(imageSdk.getImagesApiProvider("openrouter-images")).not.toBe(oldBuiltin);
    expect(imageSdk.getImagesApiProvider(api)).toBe(provider);
}
"""

OPENAI_HEADER_PAYLOAD = """
{
    let sent;
    const m = {...model, compat:{supportsExplicitPromptCacheMode:true}};
    await streamOpenAIResponses(m, context, {
        headers:{Authorization:"Bearer gateway-supplied"},
        temperature:0.25, maxTokens:90, cacheRetention:"long",
        fetch:async (_url, init) => {
            sent = JSON.parse(init.body);
            return new Response("fixture", {status:400});
        }
    }).result();
    expect(sent.temperature).toBe(0.25);
    expect(sent.max_output_tokens).toBe(90);
    expect(sent.prompt_cache_options).toEqual({ttl:"30m"});
}
"""

REGISTER = r"""
import {appendFileSync, writeFileSync} from "node:fs";
const cases = [];
const scopes = [[]];
let skipping = false;
const afterEach = callback => scopes.at(-1).push(callback);
const runOrSkip = (condition, callback) => {
    if (!condition) return callback();
    const previous = skipping;
    skipping = true;
    try { callback(); } finally { skipping = previous; }
};
const describe = (_name, callback) => {
    scopes.push([]);
    try { callback(); } finally { scopes.pop(); }
};
describe.skipIf = condition => (_name, callback) => runOrSkip(condition, callback);
describe.skip = (_name, callback) => runOrSkip(true, callback);
const register = (title, body, template) => {
    const enclosing = [...scopes].reverse();
    cases.push([title, skipping ? null : async () => {
        try { await body(); }
        finally {
            for (const scope of enclosing) for (const cleanup of [...scope].reverse()) await cleanup();
        }
    }, template]);
};
const it = (title, body) => register(title, body, title);
it.each = rows => (template, body) => {
    for (const row of rows) {
        const args = Array.isArray(row) ? row : [row];
        let index = 0;
        const title = template.replace(/%s/g, () => String(args[index++]))
            .replace(/\$name/g, () => "'" + row.name + "'");
        register(title, () => body(...args), template);
    }
};
const test = it;
"""

# Live-only suites still inventory their skipped branch, but the report records
# the reason instead of pretending it ran without credentials.
PENDING = {
    ("anthropic-thinking-disable", "disables thinking for Claude reasoning models"):
        "Requires ANTHROPIC_API_KEY and a live Anthropic endpoint; skipped locally.",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", type=Path, required=True)
    parser.add_argument("--pi", type=Path, required=True)
    parser.add_argument("--rust", type=Path, required=True)
    parser.add_argument("--suite", choices=SUITES, default="models-runtime")
    parser.add_argument("--write-report", action="store_true")
    args = parser.parse_args()
    upstream = args.upstream.resolve(strict=True)
    suite = f"packages/ai/test/{args.suite}.test.ts"
    source = upstream / suite
    report_path = HERE / "upstream-suites" / (SUITES[args.suite] + ".json")
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != PI_REVISION:
        raise SystemExit(f"Unexpected Pi revision {revision}")
    subprocess.run(["git", "-C", upstream, "diff", "--exit-code", "HEAD", "--", suite], check=True)
    inventory = extract_cases(source)
    titles = [title for title, _ in inventory]
    expected_pending = {title for (suite_name, title) in PENDING if suite_name == args.suite}
    with tempfile.TemporaryDirectory(prefix="pi-sdk-vitest-") as home:
        oracle = sdk["oracle"](upstream, source, env={"PATH": os.environ["PATH"], "HOME": home})
    oracle_pending = {row["title"] for row in oracle if row["status"] != "passed"}
    oracle_titles = [row["title"] for row in oracle]
    if (not titles or [title for title in oracle_titles if title in titles] != titles
            or oracle_pending != expected_pending or len(set(oracle_titles)) != len(oracle_titles)
            or any(row["status"] not in {"pending", "skipped"} for row in oracle if row["title"] in expected_pending)):
        statuses = [(row["title"], row["status"]) for row in oracle if row["status"] != "passed"]
        raise SystemExit(f"Unexpected Vitest inventory in {suite}: titles={oracle_titles}, statuses={statuses}")

    # Strip types before remapping the suite's implementation imports to the public SDK.
    original = sdk["strip_types"](source.read_text())
    matcher = (upstream / "node_modules/vitest/dist/index.js").resolve(strict=True).as_uri()
    # Collection stays in this process. The original bodies use Vitest's real matchers.
    vitest = re.compile(r'import \{ ([a-zA-Z, ]+) \} from "vitest";')
    match = vitest.search(original)
    if not match or original.count('from "vitest"') != 1:
        raise SystemExit(f"Unexpected Vitest imports in {suite}")
    names = set(match[1].split(", "))
    if "expect" not in names or names - {"afterEach", "describe", "it", "test", "expect", "vi"}:
        raise SystemExit(f"Unsupported Vitest declarations in {suite}: {names}")
    matchers = ", ".join(sorted(names & {"expect", "vi"}))
    original = vitest.sub('import {' + matchers + '} from ' + json.dumps(matcher) + ';', original)

    def public_module(match):
        return "from " + json.dumps(MODULES[match[1]])

    # The standalone distribution exports this provider through its lazy factory.
    # Both streams forward to the same pinned implementation used by the suite.
    original = original.replace('import { stream } from "../src/api/anthropic-messages.ts";',
                                'import { anthropicMessagesApi } from "@earendil-works/pi-ai/compat";\n'
                                'const { stream } = anthropicMessagesApi();')
    original = original.replace('import { stream as streamMistral } from "../src/api/mistral-conversations.ts";',
                                'import { streamMistral } from "@earendil-works/pi-ai/compat";')
    original = original.replace('import { stream as streamOpenAIResponses } from "../src/api/openai-responses.ts";',
                                'import { streamOpenAIResponses } from "@earendil-works/pi-ai/compat";')
    if args.suite == "fetch-option":
        for api, factory in {
            "anthropic-messages": "anthropicMessagesApi", "azure-openai-responses": "azureOpenAIResponsesApi",
            "google-generative-ai": "googleGenerativeAIApi", "google-vertex": "googleVertexApi",
            "mistral-conversations": "mistralConversationsApi", "openai-codex-responses": "openAICodexResponsesApi",
            "openai-completions": "openAICompletionsApi", "openai-responses": "openAIResponsesApi",
            "pi-messages": "piMessagesApi",
        }.items():
            original, count = re.subn(r'import \{ streamSimple as (\w+) \} from "\.\./src/api/' + api + r'\.ts";',
                                       lambda m: f'import {{ {factory} }} from "{ROOT}/compat";\n'
                                                 f'const {{ streamSimple: {m[1]} }} = {factory}();', original)
            if count != 1:
                raise SystemExit(f"Missing streamSimple import for {api}")
        original = original.replace('from "../src/api/openrouter-images.ts"', f'from "{ROOT}/compat"')
    original = original.replace('import { classify } from "../src/api/typesafe-system-one.ts";',
                                'import { builtinProviders } from "@earendil-works/pi-ai/providers/all";\n'
                                'const { classify } = builtinProviders().find(provider => provider.id === "typesafe");')
    original = original.replace('import { cloudflareWorkersAIProvider } from "../src/providers/cloudflare-workers-ai.ts";',
                                'import { builtinProviders } from "@earendil-works/pi-ai/providers/all";\n'
                                'const cloudflareWorkersAIProvider = () => builtinProviders().find(p => p.id === "cloudflare-workers-ai");')
    original = re.sub(r'from "\.\./src/([\w/-]+)\.ts"', public_module, original)
    identity = STREAM_IDENTITY if args.suite == "models-runtime" else ""
    supplement = MISTRAL_PAYLOAD_MUTATION if args.suite == "mistral-http-transport" else ""
    if args.suite == "fetch-option":
        supplement = IMAGE_REGISTRY
    if args.suite == "openai-responses-chatgpt-sign-in":
        supplement = OPENAI_HEADER_PAYLOAD
    extension = REGISTER + identity + original + supplement + sdk["EXECUTE"]
    if args.suite in {"mistral-http-transport", "typesafe-system-one"}:
        # Node and Bun may exit with an unresolved top-level await when the SDK
        # unrefs its request timeout. Vitest keeps the event loop alive for it.
        extension = ("const suiteKeepAlive = setInterval(() => {}, 1000);\n" + extension
                     + "\nclearInterval(suiteKeepAlive);")
    for label, binary in [("Pi", args.pi), ("Rust", args.rust)]:
        rows, _ = sdk["execute"](binary, extension, 120)
        if ([row["title"] for row in rows] != oracle_titles
                or [row["title"] for row in rows if row["template"] == row["title"]] != titles):
            raise SystemExit(f"{label} executed a different set or order of tests")
        skipped = {row["title"] for row in rows if row.get("skipped")}
        if skipped != expected_pending:
            raise SystemExit(f"{label} skipped {skipped}, expected {expected_pending}")
        failed = [(row["title"], row.get("error")) for row in rows if not row["passed"] and not row.get("skipped")]
        if args.suite == "validation" and label == "Pi":
            if (len(failed) != 1 or failed[0][0] != VALIDATION_LIMIT
                    or "is not a constructor" not in failed[0][1] or "validateToolArguments" not in failed[0][1]):
                raise SystemExit(f"Recheck the pinned standalone validator discrepancy: {failed}")
        elif args.suite == "mistral-http-transport" and label == "Pi":
            if (len(failed) != 1 or failed[0][0] != "applies the request timeout while waiting for an SSE chunk"
                    or "expected 'The operation timed out.' to match /timeout/i" not in failed[0][1]):
                raise SystemExit(f"Recheck the pinned standalone Mistral timeout discrepancy: {failed}")
        elif args.suite == "typesafe-system-one":
            if (len(failed) != 1 or failed[0][0] != "rejects models for other classifier APIs"
                    or "Provider typesafe has no classifier" not in failed[0][1]
                    or "Unsupported classifier API:" not in failed[0][1]):
                raise SystemExit(f"{label} unexpected classifier results: {failed}")
        elif failed:
            raise SystemExit(f"{label} assertion failures: {failed}")
        print(f"{label}: {sum(row['passed'] for row in rows)} passed, {len(failed)} failed, {len(skipped)} skipped", flush=True)

    argv = ["{python}", "tests/reference/models-runtime-parity.py", "--upstream", "{upstream}",
            "--pi", "{pi}", "--rust", "{rust}"]
    if args.suite != "models-runtime":
        argv.extend(["--suite", args.suite])
    cases = []
    for title, line in inventory:
        case = {"line": line, "title": title}
        if args.suite == "validation" and title == VALIDATION_LIMIT:
            case.update(status="divergent", reason="The original assertion passes in pinned Vitest and Rust. "
                        "The standalone Pi executable throws while TypeBox constructs the validator.")
        elif args.suite == "mistral-http-transport" and title == "applies the request timeout while waiting for an SSE chunk":
            case.update(status="divergent", reason="The original assertion passes in pinned Vitest and Rust. "
                        "The pinned standalone Pi aborts the stream but its Bun timeout message is 'The operation timed out.'.")
        elif args.suite == "typesafe-system-one" and title == "rejects models for other classifier APIs":
            case.update(status="blocked", reason="Both standalone extension hosts reject this API at public provider dispatch. "
                        "The upstream assertion targets the raw adapter error, which the standalone provider does not expose.")
        elif (args.suite, title) in PENDING:
            case.update(status="blocked", reason=PENDING[(args.suite, title)])
        else:
            case.update(status="verified", evidence="tests/reference/models-runtime-parity.py::main")
        cases.append(case)
    report = {"suite": suite, "pin": revision, "argv": argv, "command": " ".join(argv), "cases": cases}
    generated = [row for row in oracle if row["title"] not in titles]
    if generated:
        report["generated_cases"] = [
            {"fullName": row["fullName"], "status": "verified", "evidence": "tests/reference/models-runtime-parity.py::main"}
            for row in generated
        ]
    if args.write_report:
        report_path.write_text(json.dumps(report, indent=2) + "\n")
    elif report != json.loads(report_path.read_text()):
        raise SystemExit("Pinned suite inventory changed")


if __name__ == "__main__":
    main()

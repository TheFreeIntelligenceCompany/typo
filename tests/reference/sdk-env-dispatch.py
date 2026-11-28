#!/usr/bin/env python3
"""Compare credential forwarding at the extension SDK boundary using synthetic values."""
import argparse
from pathlib import Path
import runpy

execute = runpy.run_path(str(Path(__file__).with_name("agent-sdk-suite.py")))["execute"]

EXTENSION = """
import * as sdk from "@earendil-works/pi-ai";
import * as compat from "@earendil-works/pi-ai/compat";
import {writeFileSync} from "node:fs";
import {createServer} from "node:http";
const output = [];
const context = {messages:[{role:"user", content:"test", timestamp:1}]};
for (const key of Object.keys(compat).filter(k => k.startsWith("ANTHROPIC_") && k.endsWith("_ENV"))) {
    output.push([key, sdk[key] === compat[key], compat[key]]);
}
output.sort(([a], [b]) => a.localeCompare(b));
output.push(["shared", sdk.getEnvApiKey === compat.getEnvApiKey, sdk.findEnvKeys === compat.findEnvKeys]);

const template = sdk.getModel("cloudflare-ai-gateway","workers-ai/@cf/moonshotai/kimi-k2.6");
Object.assign(process.env, {CLOUDFLARE_API_KEY:"cf-test", CLOUDFLARE_ACCOUNT_ID:"account", CLOUDFLARE_GATEWAY_ID:"gateway"});
const server = createServer((req, res) => {
    req.resume();
    if (req.url.startsWith("/headers/")) {
        output.push(["header-only", req.url, req.headers.authorization ?? null, req.headers["x-api-key"] ?? null]);
        res.writeHead(400, {"content-type":"application/json"});
        res.end(JSON.stringify({error:{type:"invalid_request_error",message:"end fixture"}}));
        return;
    }
    output.push(["gateway", req.url, req.headers["cf-aig-authorization"], req.headers.authorization ?? null]);
    res.writeHead(200, {"content-type":"text/event-stream"});
    const chunk = JSON.stringify({choices:[{index:0,delta:{role:"assistant",content:"hi"},finish_reason:"stop"}]});
    res.end("data: " + chunk + "\\n\\ndata: [DONE]\\n\\n");
});
await new Promise(resolve => server.listen(0,"127.0.0.1",resolve));
try {
    const cloud = {...template, baseUrl:"http://127.0.0.1:" + server.address().port +
        "/v1/{CLOUDFLARE_ACCOUNT_ID}/{CLOUDFLARE_GATEWAY_ID}/compat"};
    for (const call of [sdk.stream, compat.streamSimple]) {
        const result = await call(cloud, context).result();
        if (result.stopReason === "error") throw Error(result.errorMessage);
    }
    for (const [api, headers] of [
        ["anthropic-messages", {"x-API-key":"header-test", "Authorization":null}],
        ["openai-responses", {"Authorization":"Bearer header-test", "x-api-key":null}],
        ["openai-completions", {"Authorization":"Bearer header-test", "x-api-key":null}],
    ]) {
        const custom = {...cloud, api, provider:"header-test", baseUrl:"http://127.0.0.1:" + server.address().port + "/headers"};
        const result = await sdk.streamSimple(custom, context, {headers}).result();
        if (result.stopReason !== "error") throw Error("expected the fixture's HTTP error");
    }
    for (const provider of ["opencode", "cloudflare-ai-gateway"]) {
        const model = {...sdk.getModel(provider,"claude-fable-5"),
            baseUrl:"http://127.0.0.1:" + server.address().port + "/headers/" + provider};
        const result = await sdk.streamSimple(model, context, {apiKey:"route-test"}).result();
        if (result.stopReason !== "error") throw Error("expected the fixture's HTTP error");
    }
} finally { server.close(); }

const capture = (_model, _context, options) => {
    output.push(options?.apiKey ?? null);
    const s = sdk.createAssistantMessageEventStream();
    s.end({});
    return s;
};
sdk.registerApiProvider({api:"fixture",stream:capture,streamSimple:capture});
const model = {provider:"openai", api:"fixture", id:"custom"};
process.env.OPENAI_API_KEY = "ambient-test";
for (const call of [sdk.stream, compat.streamSimple]) {
    for (const options of [undefined, {env:{OPENAI_API_KEY:"scoped-test"}}, {apiKey:"explicit-test"}]) {
        await call(model, context, options).result();
    }
    await call({...model,provider:"amazon-bedrock"}, context, {env:{AWS_PROFILE:"test"}}).result();
}
sdk.getApiProvider("fixture").stream(model, context);
writeFileSync("results.json",JSON.stringify(output));
export default () => {};
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    args = parser.parse_args()
    names = sorted("ANTHROPIC_" + suffix for suffix in (
        "API_KEY", "AUTH_TOKEN", "FEDERATION_RULE_ID", "IDENTITY_TOKEN_FILE",
        "OAUTH_TOKEN", "ORGANIZATION_ID", "SERVICE_ACCOUNT_ID", "WORKSPACE_ID"))
    expected = [[name + "_ENV", True, name] for name in names] + [["shared", True, True]]
    expected += [["gateway", "/v1/account/gateway/compat/chat/completions",
                  "Bearer cf-test", None]] * 2
    expected += [["header-only", "/headers/v1/messages?beta=true", None, "header-test"],
                 ["header-only", "/headers/responses", "Bearer header-test", None],
                 ["header-only", "/headers/chat/completions", "Bearer header-test", None]]
    expected += [["header-only", "/headers/opencode/v1/messages?beta=true", None, "route-test"],
                 ["header-only", "/headers/cloudflare-ai-gateway/v1/messages?beta=true", None, "route-test"]]
    expected += ["ambient-test", "scoped-test", "explicit-test", None] * 2 + [None]
    for binary in (args.pi, args.rust):
        rows, _ = execute(binary, EXTENSION, 45)
        if rows != expected:
            raise SystemExit(f"{binary.name}: {rows!r} != {expected!r}")
        print(f"{binary.name}: SDK environment exports and credential forwarding passed", flush=True)


if __name__ == "__main__":
    main()

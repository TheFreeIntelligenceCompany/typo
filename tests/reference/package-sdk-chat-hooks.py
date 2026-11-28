#!/usr/bin/env python3
"""Chat transport callback parity against Pi 1.0.0 and the Rust port.

Usage: python3 tests/reference/package-sdk-chat-hooks.py <pi> <rust>

The fixture only uses synthetic credentials, loopback HTTP servers and
alternate fixture payloads. It exercises the public SDK and model-registry
entrypoints, custom fetch, payload/response callbacks, provider stream events,
retries, timeouts, cancellation, callback failures, repeated handles,
concurrent streams and the SSE transports that accept custom fetch.
"""
import json
import re
import runpy
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sdk = runpy.run_path(str(HERE / "agent-sdk-suite.py"))
PI, RUST = [str(Path(binary).resolve()) for binary in sys.argv[1:3]]

EXT = r'''
import * as fs from "node:fs";
import * as http from "node:http";
import * as sdk from "@earendil-works/pi-ai";

const ENC = new TextEncoder();
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const CHUNK = (text, finish = null) => 'data: ' + JSON.stringify({
    id:"chatcmpl-fixture", object:"chat.completion.chunk", created:1, model:"chat-fixture",
    choices:[{index:0, delta:text === null ? {} : {content:text}, finish_reason:finish}],
}) + '\n\n';
const SSE = text => CHUNK(text, "stop") + 'data: [DONE]\n\n';
const errorData = error => error ? {name:error.name, message:String(error.message ?? error), code:error.code ?? null} : null;
const messageData = result => ({
    api:result?.api, provider:result?.provider, model:result?.model,
    stopReason:result?.stopReason, error:errorData(result?.error),
    errorMessage:result?.errorMessage ?? null,
    text:result?.content?.map(part => part.text ?? part.thinking ?? part.type).join("|") ?? null,
});

function makeOptions(label, scenario, stats, controller, extra = {}) {
    return {
        apiKey:"fixture-key",
        maxRetries:0,
        signal:controller.signal,
        fetch:async (url, init) => {
            stats.fetches += 1;
            stats.urls.push(String(url));
            const raw = init.headers instanceof Headers ? Object.fromEntries(init.headers) : (init.headers ?? {});
            const headers = Object.fromEntries(Object.entries(raw).map(([name, value]) => [name.toLowerCase(), String(value)]));
            stats.auth.push(headers.authorization ?? null);
            stats.contentTypes.push(headers["content-type"] ?? null);
            stats.signalTypes.push(init.signal?.constructor?.name ?? null);
            if (scenario === "http-error") {
                return new Response(JSON.stringify({error:{type:"invalid_request_error", message:"fixture failure"}}),
                    {status:500, headers:{"content-type":"application/json", "retry-after-ms":"0"}});
            }
            if (scenario === "retry-http") {
                if (stats.fetches < 3) {
                    return new Response(JSON.stringify({error:{message:"temporary"}}),
                        {status:503, headers:{"content-type":"application/json", "retry-after-ms":"0"}});
                }
                return new Response(SSE("retried"), {headers:{"content-type":"text/event-stream", "x-hook-response":"yes"}});
            }
            if (scenario === "retry-network") throw new Error("fixture connection refused");
            if (scenario === "timeout" || scenario === "cancel-before") {
                await new Promise(resolve => {
                    if (init.signal.aborted) resolve();
                    else init.signal.addEventListener("abort", resolve, {once:true});
                });
                (scenario === "timeout" ? stats.timeoutReasons : stats.cancelReasons)
                    .push(init.signal.reason?.name ?? String(init.signal.reason));
                throw init.signal.reason ?? new DOMException("This operation was aborted", "AbortError");
            }
            if (scenario === "slow" || scenario === "cancel-after" || scenario === "headers-idle") {
                let producerDone = false;
                const body = new ReadableStream({start(stream) {
                    const finish = () => {
                        if (producerDone) return;
                        producerDone = true;
                        stats.producerDone = true;
                        try {
                            stream.enqueue(ENC.encode(scenario === "slow" ? CHUNK(" second", "stop") : CHUNK("late", "stop")));
                            stream.enqueue(ENC.encode("data: [DONE]\n\n"));
                            stream.close();
                        } catch {}
                    };
                    if (scenario === "headers-idle") {
                        init.signal.addEventListener("abort", () => {
                            try { stream.error(init.signal.reason ?? new DOMException("This operation was aborted", "AbortError")); } catch {}
                        }, {once:true});
                        setTimeout(finish, 5000);
                    } else {
                        stream.enqueue(ENC.encode(CHUNK("first")));
                        if (scenario === "slow") {
                            stats.producerDone = false;
                            setTimeout(finish, 180);
                        } else {
                            init.signal.addEventListener("abort", () => {
                                stats.abortSeen = true;
                                try { stream.error(init.signal.reason ?? new DOMException("This operation was aborted", "AbortError")); } catch {}
                            }, {once:true});
                        }
                    }
                }});
                return new Response(body, {headers:{"content-type":"text/event-stream", "x-hook-response":"yes"}});
            }
            return new Response(SSE("success"), {headers:{"content-type":"text/event-stream", "x-hook-response":"yes"}});
        },
        onPayload:async (payload, model) => {
            stats.payloads.push(model.id);
            return payload;
        },
        onResponse:async (response, model) => {
            stats.responses.push({
                status:response.status, model:model.id,
                hookHeader:response.headers["x-hook-response"] ?? null,
                contentType:response.headers["content-type"] ?? null,
            });
        },
        onProviderStreamEvent:async (event, model) => {
            stats.providerEvents.push({model:model.id, text:event.choices?.[0]?.delta?.content ?? null});
            if (scenario === "provider-error") throw new Error("provider event boom");
        },
        ...extra,
    };
}

function statsFor(label, scenario) {
    return {label, scenario, fetches:0, payloads:[], responses:[], providerEvents:[],
        urls:[], auth:[], contentTypes:[], signalTypes:[], timeoutReasons:[], cancelReasons:[],
        producerDone:null, abortSeen:null, firstDeltaBeforeProducer:null};
}

async function runCase(label, call, scenario, extra = {}, during = false) {
    const controller = new AbortController();
    const stats = statsFor(label, scenario);
    const options = makeOptions(label, scenario, stats, controller, extra);
    if (scenario === "cancel-before") setTimeout(() => controller.abort(), 20);
    try {
        const stream = call(options);
        if (during) {
            for await (const event of stream) {
                if (event.type === "text_delta") {
                    stats.firstDeltaBeforeProducer = stats.producerDone === false;
                    if (scenario === "cancel-after") controller.abort();
                }
            }
            stats.result = messageData(await stream.result());
        } else {
            stats.result = messageData(await stream.result());
        }
    } catch (error) {
        stats.throw = errorData(error);
    }
    return stats;
}

function eventName(event) {
    return event?.type ?? "chunk";
}

export default pi => {
    const catalog = sdk.getModel("openai", "gpt-4.1");
    const sdkModel = {...catalog, id:"chat-fixture", api:"openai-completions", baseUrl:"http://127.0.0.1:9/v1"};
    pi.registerProvider("fixture-chat", {
        api:"openai-completions", baseUrl:"http://127.0.0.1:9/v1", apiKey:"provider-key",
        models:[{...catalog, provider:"fixture-chat", id:"chat-model", name:"Chat model",
            api:"openai-completions", baseUrl:"http://127.0.0.1:9/v1"}],
    });
    pi.on("session_start", async (_event, ctx) => {
        const registryModel = ctx.modelRegistry.find("fixture-chat", "chat-model");
        const entries = [
            ["sdk.simple", options => sdk.streamSimple(sdkModel, {messages:[{role:"user",content:"x",timestamp:1}]}, options)],
            ["sdk.stream", options => sdk.stream(sdkModel, {messages:[{role:"user",content:"x",timestamp:1}]}, options)],
            ["registry.simple", options => ctx.modelRegistry.streamSimple(registryModel, {messages:[{role:"user",content:"x",timestamp:1}]}, options)],
            ["registry.stream", options => ctx.modelRegistry.stream(registryModel, {messages:[{role:"user",content:"x",timestamp:1}]}, options)],
        ];
        const output = {cases:[]};
        // A custom body can observe precisely when the SDK starts consuming it.
        const pullOrder = [];
        let chunks = 0;
        let responseBody;
        const observed = await entries[0][1]({
            apiKey:"fixture", maxRetries:0,
            fetch:async () => new Response(responseBody = new ReadableStream({
                pull(source) {
                    pullOrder.push("pull");
                    if (chunks++ === 0) source.enqueue(ENC.encode(CHUNK("body", "stop")));
                    else source.close();
                },
            }, {highWaterMark:0}), {headers:{"content-type":"text/event-stream"}}),
            onResponse:async () => {
                pullOrder.push({headers:true, locked:responseBody.locked});
                await sleep(30);
                pullOrder.push("ready");
            },
        }).result();
        output.pullOrder = {order:pullOrder, reason:observed.stopReason, locked:responseBody.locked};
        for (const [label, call] of entries) {
            output.cases.push(await runCase(label + ".success", call, "success"));
            output.cases.push(await runCase(label + ".http-error", call, "http-error"));
        }
        const call = entries[0][1];
        output.cases.push(await runCase("sdk.retry-http", call, "retry-http", {maxRetries:2}));
        output.cases.push(await runCase("sdk.retry-network", call, "retry-network", {maxRetries:2}));
        output.cases.push(await runCase("sdk.timeout", call, "timeout", {maxRetries:1, timeoutMs:20}));
        output.cases.push(await runCase("sdk.cancel-before", call, "cancel-before"));
        output.cases.push(await runCase("sdk.headers-idle", call, "headers-idle", {}, false));
        output.cases.push(await runCase("sdk.cancel-after", call, "cancel-after", {}, true));
        output.cases.push(await runCase("sdk.slow", call, "slow", {}, true));
        output.cases.push(await runCase("sdk.onResponse-throw", call, "success", {
            maxRetries:2,
            onResponse:() => { throw new Error("response boom"); },
        }));
        output.cases.push(await runCase("sdk.provider-throw", call, "provider-error", {maxRetries:2}));

        // A previously aborted controller fires after the fetch response has
        // headers; cancellation must still be reported without a retry.
        const idleController = new AbortController();
        const idleStats = statsFor("idle", "headers-idle");
        const idleOptions = makeOptions("idle", "headers-idle", idleStats, idleController);
        const idleStream = call(idleOptions);
        setTimeout(() => idleController.abort(), 100);
        idleStats.result = messageData(await idleStream.result());
        output.cases.push(idleStats);

        const repeatController = new AbortController();
        const repeatStats = statsFor("repeat", "success");
        const repeatOptions = makeOptions("repeat", "success", repeatStats, repeatController);
        output.repeat = {
            fetches:0, payloads:0, responses:0, providerEvents:0, results:[],
        };
        for (let index = 0; index < 3; index += 1) {
            output.repeat.results.push(messageData(await call(repeatOptions).result()));
        }
        output.repeat = {
            fetches:repeatStats.fetches, payloads:repeatStats.payloads.length,
            responses:repeatStats.responses.length, providerEvents:repeatStats.providerEvents.length,
            results:output.repeat.results,
        };

        output.concurrent = await Promise.all(entries.slice(0, 2).map(async ([label, concurrentCall], index) => {
            const controller = new AbortController();
            const stats = statsFor(label, "concurrent");
            const options = makeOptions(label, "concurrent", stats, controller, {
                fetch:async () => {
                    stats.fetches += 1;
                    const body = new ReadableStream({async start(stream) {
                        stream.enqueue(ENC.encode(CHUNK(index === 0 ? "left" : "right")));
                        await sleep(index === 0 ? 5 : 15);
                        stream.enqueue(ENC.encode(CHUNK("-two", "stop")));
                        stream.enqueue(ENC.encode("data: [DONE]\n\n"));
                        stream.close();
                    }});
                    return new Response(body, {headers:{"content-type":"text/event-stream"}});
                },
            });
            return {
                label,
                result:messageData(await concurrentCall(options).result()),
                providerEvents:stats.providerEvents.length,
                responses:stats.responses.length,
            };
        }));

        // Native transports that accept custom fetch, plus the Google adapters
        // that reject a non-global fetch before onPayload.
        let transportStatus = 200;
        const server = http.createServer((request, response) => {
            let body = "";
            request.on("data", chunk => { body += chunk; });
            request.on("end", () => {
                let kind = "responses";
                if (request.url.includes("/anthropic/")) kind = "anthropic";
                else if (request.url.includes("/google/")) kind = "google";
                else if (request.url.includes("/mistral/")) kind = "mistral";
                else if (request.url.includes("/pi/")) kind = "pi";
                else if (request.url.includes("/codex/")) kind = "codex";
                response.statusCode = transportStatus;
                response.setHeader("x-transport", kind);
                if (transportStatus !== 200) {
                    response.setHeader("content-type", "application/json");
                    response.end(JSON.stringify({error:{message:"fixture failure", code:"fixture"}}));
                } else {
                    response.setHeader("content-type", "text/event-stream");
                    response.end(transportBodies[kind] ?? transportBodies.responses);
                }
            });
        });
        await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
        const baseUrl = `http://127.0.0.1:${server.address().port}`;
        const codexClaims = Buffer.from(JSON.stringify({
            "https://api.openai.com/auth":{chatgpt_account_id:"acct-fixture"},
        })).toString("base64url");
        const codexToken = `e30.${codexClaims}.signature`;
        const transports = [
            ["anthropic", sdk.getModel("anthropic", "claude-sonnet-4-5"), baseUrl + "/anthropic", true],
            ["google-custom-fetch", sdk.getModel("google", "gemini-2.5-flash"), baseUrl + "/google/v1beta", true],
            ["google-native", sdk.getModel("google", "gemini-2.5-flash"), baseUrl + "/google/v1beta", false],
            ["google-vertex-custom-fetch", {...sdk.getModel("google-vertex", "gemini-2.5-flash"),
                baseUrl:baseUrl + "/vertex", project:"fixture-project", location:"us-central1"}, baseUrl + "/vertex", true],
            ["codex-sse", {id:"gpt-5.1-codex", name:"GPT-5.1 Codex",
                api:"openai-codex-responses", provider:"openai-codex", baseUrl:baseUrl + "/codex",
                reasoning:true, input:["text"], cost:{input:0, output:0, cacheRead:0, cacheWrite:0},
                contextWindow:400000, maxTokens:128000}, baseUrl + "/codex", true, {transport:"sse"}],
            ["mistral", sdk.getModel("mistral", "mistral-large-latest"), baseUrl + "/mistral", true],
            ["pi-messages", sdk.getModel("radius", "balanced"), baseUrl + "/pi", true],
            ["responses", sdk.getModel("openai", "gpt-4.1"), baseUrl + "/openai", true],
        ];
        const runTransport = async (label, model, base, custom, status, extraOptions = {}) => {
            const stats = statsFor(label, "transport");
            transportStatus = status;
            let result;
            try {
                result = await sdk.streamSimple({...model, baseUrl:base},
                    {messages:[{role:"user",content:"x",timestamp:1}]},
                    {
                        apiKey:model.provider === "openai-codex" ? codexToken : "fixture-key",
                        maxRetries:0, ...extraOptions,
                        ...(custom && {fetch:async (url, init) => {
                            stats.fetches += 1;
                            return fetch(url, init);
                        }}),
                        onPayload:payload => { stats.payloads.push(model.id); return payload; },
                        onResponse:response => stats.responses.push({
                            status:response.status, transport:response.headers["x-transport"] ?? null,
                        }),
                        onProviderStreamEvent:event => stats.providerEvents.push(eventName(event)),
                    }).result();
            } catch (error) {
                result = {stopReason:"throw", errorMessage:String(error.message ?? error)};
            }
            return {
                label:label + (status === 200 ? "" : ".http-error"), api:model.api,
                fetches:stats.fetches, payloads:stats.payloads.length,
                responses:stats.responses, providerEvents:stats.providerEvents,
                result:messageData(result),
            };
        };
        output.transports = [];
        for (const [label, model, base, custom, extra] of transports) {
            output.transports.push(await runTransport(label, model, base, custom, 200, extra));
        }
        for (const [label, model, base, custom, extra] of transports.filter(([label]) =>
            !label.startsWith("google-custom") && !label.startsWith("google-vertex"))) {
            output.transports.push(await runTransport(label, model, base, custom, 500, extra));
        }
        server.close();
        fs.writeFileSync("results.json", JSON.stringify(output));
    });
};

const transportBodies = {
    anthropic: [
        {type:"message_start", message:{id:"msg_fixture", model:"m", usage:{input_tokens:10, output_tokens:1}}},
        {type:"content_block_start", index:0, content_block:{type:"text", text:""}},
        {type:"content_block_delta", index:0, delta:{type:"text_delta", text:"alpha omega"}},
        {type:"content_block_stop", index:0},
        {type:"message_delta", delta:{stop_reason:"end_turn"}, usage:{output_tokens:5}},
        {type:"message_stop"},
    ].map(event => `event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`).join(""),
    google: `data: ${JSON.stringify({candidates:[{content:{role:"model", parts:[{text:"alpha omega"}]}, finishReason:"STOP"}], usageMetadata:{promptTokenCount:10, candidatesTokenCount:5, totalTokenCount:15}})}\n\n`,
    mistral: `data: ${JSON.stringify({id:"cmpl_fixture", choices:[{index:0, delta:{content:[{type:"text", text:"alpha omega"}]}, finish_reason:"stop"}], usage:{prompt_tokens:10, completion_tokens:5, total_tokens:15}})}\n\n`,
    pi: [
        {type:"start"},
        {type:"text_start", contentIndex:0},
        {type:"text_delta", contentIndex:0, delta:"alpha omega"},
        {type:"text_end", contentIndex:0, content:"alpha omega"},
        {type:"done", reason:"stop", usage:{input:10, output:5, cacheRead:0, cacheWrite:0, totalTokens:15}},
    ].map(event => `data: ${JSON.stringify(event)}\n\n`).join(""),
    responses: [
        {type:"response.created", response:{id:"resp_fixture", status:"in_progress"}},
        {type:"response.output_item.added", output_index:0, item:{type:"message", id:"msg_1", role:"assistant", content:[], status:"in_progress"}},
        {type:"response.content_part.added", output_index:0, item_id:"msg_1", content_index:0, part:{type:"output_text", text:"", annotations:[]}},
        {type:"response.output_text.delta", output_index:0, item_id:"msg_1", content_index:0, delta:"alpha omega"},
        {type:"response.output_text.done", output_index:0, item_id:"msg_1", content_index:0, text:"alpha omega"},
        {type:"response.content_part.done", output_index:0, item_id:"msg_1", content_index:0, part:{type:"output_text", text:"alpha omega", annotations:[]}},
        {type:"response.output_item.done", output_index:0, item:{type:"message", id:"msg_1", role:"assistant", status:"completed", content:[{type:"output_text", text:"alpha omega", annotations:[]}]}},
        {type:"response.completed", response:{id:"resp_fixture", status:"completed", output:[{type:"message", id:"msg_1", role:"assistant", status:"completed", content:[{type:"output_text", text:"alpha omega", annotations:[]}]}], usage:{input_tokens:10, output_tokens:5, total_tokens:15}}},
    ].map(event => `data: ${JSON.stringify(event)}\n\n`).join(""),
};
'''


def normalize(value):
    if isinstance(value, str):
        value = re.sub(r"https?://127\.0\.0\.1:\d+", "<loopback>", value)
        return value
    if isinstance(value, list):
        return [normalize(item) for item in value]
    if isinstance(value, dict):
        return {key: normalize(item) for key, item in value.items()}
    return value


def execute(binary):
    rows, _ = sdk["execute"](Path(binary), EXT, 120)
    return normalize(rows)


def main():
    official = execute(PI)
    rust = execute(RUST)
    if official != rust:
        print(json.dumps({"official":official, "rust":rust}, indent=2))
        raise SystemExit("chat transport callback parity mismatch")
    print(json.dumps(rust, indent=2))
    print("chat transport hooks match")


if __name__ == "__main__":
    main()

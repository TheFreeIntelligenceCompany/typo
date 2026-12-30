#![cfg(unix)]
#[path = "fixtures/chat_sse.rs"]
mod chat_sse;

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};
struct Project {
    dir: PathBuf,
    agent: PathBuf,
    cwd: PathBuf,
}
impl Project {
    fn new(label: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("typo-resources-{label}-{}", std::process::id()));
        let agent = dir.join("agent");
        let cwd = dir.join("project/nested");
        fs::create_dir_all(&agent).unwrap();
        fs::create_dir_all(cwd.join(".pi/prompts")).unwrap();
        let curl = dir.join("curl");
        fs::write(&curl,"#!/bin/sh\ncat > request\nprintf 'data: %s\\n\\n' '{\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}'\n").unwrap();
        fs::set_permissions(curl, fs::Permissions::from_mode(0o700)).unwrap();
        Self { dir, agent, cwd }
    }
    fn enable_node(&self) {
        let node = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|dir| dir.join("node"))
            .find(|path| path.is_file())
            .expect("Node.js for Code Mode");
        std::os::unix::fs::symlink(node, self.dir.join("node")).unwrap();
    }
    fn run(&self, args: &[&str]) -> std::process::Output {
        let out = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["--no-session", "-p"])
            .args(args)
            // Hermetic, like `Fixture::command` in tests/events.rs: an inherited provider key makes
            // Typo pick a provider whose wire format this fixture does not speak, and an inherited
            // `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below. `PATH` is put back
            // because the binary needs a shell and `curl`; a chain setting its own overrides this.
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &self.dir)
            .env("PI_CODING_AGENT_DIR", &self.agent)
            .env("OPENROUTER_API_KEY", "fixture")
            .env("PATH", format!("{}:/usr/bin:/bin", self.dir.display()))
            .current_dir(&self.cwd)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }
    fn request(&self, args: &[&str]) -> json::JsonValue {
        self.run(args);
        self.request_payload()
    }
    fn payload(&self, name: &str) -> json::JsonValue {
        let req = fs::read_to_string(self.cwd.join(name)).unwrap();
        let payload = json::parse(
            req.lines()
                .find_map(|s| s.strip_prefix("data-binary = "))
                .unwrap(),
        )
        .unwrap();
        json::parse(payload.as_str().unwrap()).unwrap()
    }
    fn request_payload(&self) -> json::JsonValue {
        self.payload("request")
    }
    fn rpc(&self, args: &[&str], command: &str) -> (json::JsonValue, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["--mode", "rpc", "--no-session"])
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &self.dir)
            .env("PI_CODING_AGENT_DIR", &self.agent)
            .env("PI_OFFLINE", "1")
            .env("PI_SKIP_VERSION_CHECK", "1")
            .current_dir(&self.cwd)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            writeln!(
                child.stdin.take().unwrap(),
                "{}",
                json::object! {"type": command}.dump()
            )
            .unwrap();
        }
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let response = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .find(|message| message["command"] == command)
            .unwrap();
        (response, String::from_utf8(output.stderr).unwrap())
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
#[test]
fn extension_transcript_helpers_resolve_prompt_sections_and_tool_changes() {
    let p = Project::new("transcript-helpers");
    p.enable_node();
    let extension = p.cwd.join("transcript.mjs");
    fs::write(&extension, r#"
        import assert from "node:assert/strict";
        import {writeFileSync} from "node:fs";
        import * as ai from "@earendil-works/pi-ai";
        export default async () => {
            const tool = {name:"lookup", description:"old", parameters:{type:"object"}};
            const replacement = {...tool, description:"new"};
            const change = ai.getToolStateChanges([tool], [replacement]);
            assert.deepEqual(change.toolsRemoved, [{name:"lookup"}]);
            const user = {role:"user", content:"hello", timestamp:1};
            const update = {role:"system", content:"", sections:{project:"local"}, timestamp:2, ...change};
            const context = ai.normalizeContext({systemPrompt:"base", tools:[tool], messages:[user, update]});
            assert.equal(ai.getCurrentSystemPrompt(context.messages), "base\n\nlocal");
            assert.match(ai.renderSystemMessageUpdate(update), /Updated system prompt section "project"/);
            assert.deepEqual(ai.resolveTranscript(context, false).messages, [
                {role:"system", content:"base", sections:{project:"local"}, toolsAdded:[replacement], timestamp:0}, user
            ]);
            assert.equal(ai.resolveTranscript(context, true), context);
            assert.ok(ai.hasToolRedefinitions(context.messages));
            assert.deepEqual(ai.getDeclaredTools(context.messages), [replacement]);
            assert.deepEqual(ai.resolveTranscriptTools(context.messages, true), {requestTools:[replacement], anchorsAdditions:false});
            const model = {id:"demo", provider:"fixture", api:"custom", reasoning:true, thinkingLevelMap:{high:null, xhigh:"more"}};
            assert.equal(ai.hasApi(model, "custom"), true);
            assert.equal(ai.modelsAreEqual(model, {...model, type:"chat"}), true);
            assert.equal(ai.clampThinkingLevel(model, "high"), "xhigh");
            model.cost = {input:1, output:2, cacheRead:0.1, cacheWrite:1.25, tiers:[
                {inputTokensAbove:10, input:4, output:8, cacheRead:1, cacheWrite:5}
            ]};
            const usage = {input:5, output:1, cacheRead:4, cacheWrite:3, cacheWrite1h:2, cost:{}};
            assert.equal(ai.calculateCost(model, usage).cacheWrite, 21 / 1_000_000);
            assert.equal(ai.isContextOverflow({stopReason:"error", errorMessage:"context length exceeded"}), true);
            const stream = new ai.EventStream(x => x.done, x => x.value);
            const a = stream[Symbol.asyncIterator]().next(), b = stream[Symbol.asyncIterator]().next();
            stream.push({done:false, value:"first"});
            stream.push({done:true, value:"final"});
            assert.equal((await a).value.value, "first");
            assert.equal((await b).value.value, "final");
            assert.equal(await stream.result(), "final");
            writeFileSync("helpers-verified", "ok");
        };
    "#).unwrap();
    let out = p.run(&["-e", extension.to_str().unwrap(), "hello"]);
    assert!(
        p.cwd.join("helpers-verified").is_file(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn extension_arguments_are_prepared_once_and_validated_before_hooks_or_execution() {
    for hooks in [false, true] {
        let p = Project::new(&format!("validate-tool-{hooks}"));
        p.enable_node();
        let extension = p.cwd.join("checked.mjs");
        if hooks {
            fs::write(p.cwd.join("enable-hooks"), "").unwrap();
        }
        fs::write(&extension,r#"
            import fs from "node:fs";
            import {Type, validateToolCall} from "@earendil-works/pi-ai";
            export default pi => {
                const schema=Type.Object({count:Type.Integer({minimum:2}), tag:Type.Optional(Type.Union([Type.String(),Type.Null()]))},{additionalProperties:false});
                const tool={name:"checked", parameters:schema, description:"check arguments",
                    prepareArguments(raw) {
                        fs.appendFileSync("prepared", JSON.stringify(raw)+"\n");
                        return {count:raw.original, tag:null};
                    },
                    async execute(id,args) {
                        fs.appendFileSync("executed", JSON.stringify(args)+"\n");
                        return {content:[{type:"text",text:"accepted"}]};
                    }
                };
                validateToolCall([tool],{name:"checked",arguments:{count:3}});
                pi.registerTool(tool);
                if(fs.existsSync("enable-hooks")) pi.on("tool_call",event=>{
                    fs.appendFileSync("seen-hook",JSON.stringify(event.input)+"\n");
                });
            };
        "#).unwrap();
        let calls = ["1", "4"]
            .into_iter()
            .map(|value| {
                json::object! {
                    id:format!("call-{value}"), "type":"function", function:{
                        name:"checked",arguments:json::object!{original:value}.dump()
                    }
                }
            })
            .collect::<Vec<_>>();
        fs::write(p.cwd.join("calls"), chat_sse::tool_calls(calls)).unwrap();
        fs::write(p.dir.join("curl"), "#!/bin/sh\nif [ -f previous ]; then cat > request; printf 'data: %s\\n\\n' '{\"choices\":[{\"delta\":{\"content\":\"done\"},\"finish_reason\":\"stop\"}]}'; else cat > previous; cat calls; fi\n").unwrap();
        let body = p.request(&[
            "-e",
            extension.to_str().unwrap(),
            "--tools",
            "checked",
            "check",
        ]);
        let results = body["messages"]
            .members()
            .filter(|m| m["role"] == "tool")
            .collect::<Vec<_>>();
        assert_eq!(results.len(), 2);
        assert!(
            results
                .iter()
                .any(|m| m["content"].dump().contains("Validation failed for tool"))
        );
        assert!(
            results
                .iter()
                .any(|m| m["content"].dump().contains("accepted"))
        );
        assert_eq!(
            fs::read_to_string(p.cwd.join("prepared"))
                .unwrap()
                .lines()
                .count(),
            2
        );
        let executed = fs::read_to_string(p.cwd.join("executed")).unwrap();
        assert_eq!(
            json::parse(executed.trim()).unwrap(),
            json::object! {count:4,tag:json::JsonValue::Null}
        );
        if hooks {
            assert_eq!(
                fs::read_to_string(p.cwd.join("seen-hook")).unwrap(),
                executed
            );
        }
    }
}

#[test]
fn extension_model_registry_resolves_provider_auth_without_a_model() {
    let p = Project::new("extension-provider-auth");
    p.enable_node();
    fs::write(p.agent.join("models.json"), r#"{"providers":{"private":{"api":"openai-completions","baseUrl":"http://fixture","apiKey":"ignored","headers":{"x-tenant":"${TENANT}"},"authHeader":true,"models":[{"id":"one","headers":{"model-only":"omitted"}}]},"broken":{"apiKey":"${MISSING_TEST_AUTH_KEY}"},"configured":{"apiKey":"from-config"}}}"#).unwrap();
    fs::write(p.agent.join("auth.json"), r#"{
        "private":{"type":"api_key","key":"stored-key","env":{"TENANT":"one"}},
        "orphan":{"type":"api_key","key":"unknown"},
        "oauth-fixture":{"type":"oauth","access":"fixture","refresh":"unused","expires":5000000000000},
        "kimi-coding":{"type":"oauth","access":"kimi","refresh":"unused","expires":5000000000000},
        "cloudflare-ai-gateway":{"type":"api_key","key":"gateway","env":{"CLOUDFLARE_ACCOUNT_ID":"account","CLOUDFLARE_GATEWAY_ID":"route"}}
    }"#).unwrap();
    let extension = p.cwd.join("auth.mjs");
    fs::write(&extension, r#"
        import assert from "node:assert/strict";
        import {writeFileSync} from "node:fs";
        export default pi => {
            pi.registerVirtualModel({provider:"router",id:"one",name:"Router",route(){}});
            pi.registerProvider("oauth-fixture",{
                baseUrl:"http://fixture",headers:{"x-test":"value"},
                oauth:{name:"Fixture",login(){},refreshToken(){throw Error("unexpected refresh")},getApiKey:credential=>"oauth-"+credential.access}
            });
            pi.on("session_start",async (_event,ctx)=>{
                const r=ctx.modelRegistry;
                assert.deepEqual(await r.getProviderAuth("private"),{
                    auth:{apiKey:"stored-key",headers:{"x-tenant":"one",Authorization:"Bearer stored-key"}},
                    env:{TENANT:"one"},source:"stored credential"
                });
                assert.deepEqual(await r.getProviderAuth("configured"),{auth:{apiKey:"from-config"},source:"configured API key"});
                assert.deepEqual(await r.getProviderAuth("openrouter"),{auth:{apiKey:"fixture"},source:"OPENROUTER_API_KEY"});
                assert.deepEqual(await r.getProviderAuth("router"),{auth:{},source:"virtual"});
                assert.deepEqual(await r.getProviderAuth("oauth-fixture"),{auth:{apiKey:"oauth-fixture",headers:{"x-test":"value"}},source:"OAuth"});
                assert.deepEqual(await r.getProviderAuth("kimi-coding"),{auth:{headers:{Authorization:"Bearer kimi"}},source:"OAuth"});
                assert.equal(await r.getApiKeyForProvider("kimi-coding"),undefined);
                assert.deepEqual(await r.getProviderAuth("cloudflare-ai-gateway"),{
                    auth:{headers:{"cf-aig-authorization":"Bearer gateway",Authorization:null,"x-api-key":null}},
                    env:{CLOUDFLARE_ACCOUNT_ID:"account",CLOUDFLARE_GATEWAY_ID:"route"},source:"stored credential"
                });
                assert.equal(await r.getApiKeyForProvider("cloudflare-ai-gateway"),undefined);
                assert.equal(await r.getProviderAuth("orphan"),undefined);
                assert.equal(await r.getProviderAuth("unknown"),undefined);
                await assert.rejects(r.getProviderAuth("broken"));
                assert.equal(await r.getApiKeyForProvider("broken"),undefined);
                writeFileSync("auth-ok","ok");
            });
        };
    "#).unwrap();
    let output = p.run(&["-e", extension.to_str().unwrap()]);
    assert!(
        p.cwd.join("auth-ok").is_file(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn extension_model_registry_classifies_through_the_native_provider() {
    let p = Project::new("extension-classification");
    p.enable_node();
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/codemode_classifier.py"),
    )
    .unwrap();
    let extension = p.cwd.join("classifier.mjs");
    fs::write(&extension, r#"
        import assert from "node:assert/strict";
        import {writeFileSync} from "node:fs";
        export default pi => pi.on("session_start", async (_event, ctx) => {
            const model = ctx.modelRegistry.getModelOfType("classifier", "openrouter", "typesafe/jev-1.13");
            assert.ok(model);
            assert.ok((await ctx.modelRegistry.getAvailableOfType("classifier", "openrouter"))
                .some(candidate => candidate.id === model.id));
            assert.deepEqual(await ctx.modelRegistry.getAvailableOfType("classifier", "missing-provider"), []);
            await assert.rejects(
                ctx.modelRegistry.getAvailableOfType("classifier", undefined, {signal:AbortSignal.abort()}),
                /Request was aborted/
            );
            assert.equal(await ctx.modelRegistry.getApiKeyForProvider("openrouter"),"fixture");
            assert.equal(await ctx.modelRegistry.getApiKeyForProvider("missing-provider"),undefined);
            const questions = {
                b:{type:"bool",instructions:"relevant?",criteria:{true:"yes",false:"no"}},
                c:{type:"choice",instructions:"choose",criteria:{x:"first"}},
                s:{type:"score",instructions:"rate",criteria:["low","high"]}
            };
            const [good,bad,invalid] = await Promise.all([
                ctx.modelRegistry.classify(model,{state:{},questions}),
                ctx.modelRegistry.classify(model,{state:{bad:true},questions}),
                ctx.modelRegistry.classify(model,{state:{},questions:{b:{...questions.b,criteria:{}}}})
            ]);
            assert.equal(good.answers.b.probability,0.8);
            assert.equal(good.usage.totalTokens,13);
            assert.equal(bad.stopReason,"error");
            assert.equal(bad.usage.totalTokens,13);
            assert.equal(invalid.stopReason,"error");
            assert.match(invalid.errorMessage,/invalid criteria/);
            const modelsPath = process.env.PI_CODING_AGENT_DIR + "/models.json";
            writeFileSync(modelsPath, JSON.stringify({providers:{
                "fresh-provider":{api:"openai-completions",baseUrl:"http://localhost",models:[{id:"fresh"}]},
                "other-provider":{api:"openai-completions",baseUrl:"http://localhost",models:[{id:"other"}]}
            }}));
            assert.equal(ctx.modelRegistry.find("fresh-provider","fresh"),undefined);
            assert.deepEqual(await ctx.modelRegistry.refresh({allowNetwork:false,signal:AbortSignal.abort()}),
                {aborted:true,errors:new Map()});
            assert.equal(ctx.modelRegistry.find("fresh-provider","fresh"),undefined);
            assert.deepEqual(await ctx.modelRegistry.refresh({allowNetwork:false,providers:["fresh-provider"]}),
                {aborted:false,errors:new Map()});
            assert.equal(ctx.modelRegistry.find("fresh-provider","fresh").id,"fresh");
            assert.throws(() => pi.registerVirtualModel({
                provider:"fresh-provider",id:"fresh",name:"Conflict",route(){}
            }),/conflicts with a physical model/);
            assert.equal(ctx.modelRegistry.find("other-provider","other"),undefined);
            assert.deepEqual(await ctx.modelRegistry.refresh({allowNetwork:false}),{aborted:false,errors:new Map()});
            assert.equal(ctx.modelRegistry.find("other-provider","other").id,"other");
            writeFileSync("classified","ok");
        });
    "#).unwrap();
    let output = p.run(&["-e", extension.to_str().unwrap()]);
    assert!(
        p.cwd.join("classified").is_file(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn sdk_and_registry_stream_the_model_supplied_by_the_extension() {
    assert!(
        Command::new("python3")
            .args([
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/reference/chat-model-route.py"),
                env!("CARGO_BIN_EXE_typo"),
            ])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn extension_model_registry_streams_native_chat_events() {
    let p = Project::new("extension-chat");
    p.enable_node();
    fs::write(p.dir.join("curl"), r#"#!/bin/sh
cat > request
cat request >> all-requests
case "$(cat request)" in
*'fixture tool preview'*)
    printf '%s\n\n' 'data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read","arguments":"{\"path\":\"exa"}}]},"finish_reason":null}]}' 'data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"mple\"}"}}]},"finish_reason":"tool_calls"}]}' 'data: [DONE]'
    exit 0 ;;
esac
printf '%s\n\n' 'data: {"choices":[{"delta":{"content":"Hello"},"finish_reason":null}]}' 'data: {"choices":[{"delta":{"content":" world"},"finish_reason":"stop"}]}' 'data: [DONE]'
"#).unwrap();
    let extension = p.cwd.join("stream.mjs");
    fs::write(&extension, r#"
        import assert from "node:assert/strict";
        import {writeFileSync} from "node:fs";
        import {createAssistantMessageEventStream} from "@earendil-works/pi-ai";
        export default pi => {
          pi.registerProvider("transcript-fixture",{
            api:"fixture-transcript",baseUrl:"https://fixture.invalid",apiKey:"fixture",
            models:[{id:"transcript",name:"Transcript",contextWindow:8192,maxTokens:1024}],
            streamSimple(model,{messages}) {
                assert.equal(messages.length,1);
                assert.equal(messages[0].role,"user");
                const stream = createAssistantMessageEventStream();
                const message = {
                    role:"assistant",content:[{type:"text",text:"normalized"}],
                    api:model.api,provider:model.provider,model:model.id,timestamp:0,stopReason:"stop",
                    usage:{input:0,output:0,cacheRead:0,cacheWrite:0,totalTokens:0,
                        cost:{input:0,output:0,cacheRead:0,cacheWrite:0,total:0}}
                };
                stream.push({type:"start",partial:message});
                stream.push({type:"done",reason:"stop",message});
                stream.end();
                return stream;
            },
          });
          pi.registerVirtualModel({provider:"router",id:"chat",name:"Fixture router",
            route(request, ctx) {
                assert.equal(request.reason,"direct");
                assert.equal(request.state,undefined);
                return {model:ctx.modelRegistry.find("openrouter","openai/gpt-4o-mini"),thinkingLevel:"off"};
            }
          });
          pi.registerVirtualModel({provider:"openrouter",id:"fixture-virtual",name:"Same provider router",
            route:(_request, ctx) => ({
                model:ctx.modelRegistry.find("openrouter","openai/gpt-4o-mini"),thinkingLevel:"off"
            })
          });
          pi.on("session_start", async (_event, ctx) => {
            const transcript = await ctx.modelRegistry.streamSimple(
                ctx.modelRegistry.find("transcript-fixture","transcript"),
                {systemPrompt:"",tools:[],messages:[{role:"user",content:"fixture",timestamp:0}]},
            ).result();
            assert.equal(transcript.content[0]?.text,"normalized",transcript.errorMessage);
            const model = ctx.modelRegistry.find("openrouter", "openai/gpt-4o-mini");
            const auth = await ctx.modelRegistry.getApiKeyAndHeaders({
                ...model, headers:{"X-Caller":"from-model"}
            });
            assert.equal(auth.ok,true);
            assert.equal(auth.apiKey,"fixture");
            assert.equal(auth.headers["X-Caller"],"from-model");
            const compatibility = await ctx.modelRegistry.getApiKeyAndHeaders({
                ...model, provider:"fixture-unregistered", headers:{"X-Caller":"from-model"}
            });
            assert.deepEqual(compatibility,{ok:true,headers:{"X-Caller":"from-model"}});
            const stream = ctx.modelRegistry.streamSimple(model, {
                systemPrompt: "fixture system",
                messages:[{role:"user",content:"fixture prompt",timestamp:0}]
            }, {maxTokens:32,temperature:0.3,apiKey:"physical-key",headers:{"X-Direct":"physical"}});
            const deltas = [];
            const types = [];
            for await (const event of stream) {
                types.push(event.type);
                if (event.type === "text_delta") deltas.push(event.partial.content[0].text);
            }
            assert.deepEqual(deltas,["Hello","Hello world"]);
            assert.deepEqual(types,["start","text_start","text_delta","text_delta","text_end","done"]);
            assert.equal((await stream.result()).content[0].text,"Hello world");
            const tool = ctx.modelRegistry.streamSimple(model,{messages:[
                {role:"user",content:"fixture tool preview",timestamp:0}
            ]});
            const previews = [];
            for await (const event of tool) {
                if (event.type === "toolcall_delta") previews.push(event.partial.content[event.contentIndex].arguments);
            }
            assert.deepEqual(previews,[{path:"exa"},{path:"example"}]);
            assert.equal((await tool.result()).stopReason,"toolUse");
            const virtual = ctx.modelRegistry.find("router","chat");
            const context = {systemPrompt:"fixture system",messages:[{role:"user",content:"fixture prompt",timestamp:0}]};
            const routed = await ctx.modelRegistry.streamSimple(virtual,context,{
                apiKey:"must-not-cross-provider",headers:{"X-Direct":"must-not-cross-provider"}
            }).result();
            assert.equal(routed.model,"openai/gpt-4o-mini");
            const unrouted = await ctx.modelRegistry.stream(virtual,context).result();
            assert.match(unrouted.errorMessage,/must be routed before streaming/);
            const same = ctx.modelRegistry.find("openrouter","fixture-virtual");
            const result = await ctx.modelRegistry.streamSimple(same,context,{
                apiKey:"same-provider-key",headers:{"X-Direct":"same-provider"}
            }).result();
            assert.equal(result.model,"openai/gpt-4o-mini");
            writeFileSync("streamed","ok");
          });
        };
    "#).unwrap();
    let output = p.run(&["-e", extension.to_str().unwrap()]);
    assert!(
        p.cwd.join("streamed").is_file(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let request = p.request_payload();
    assert_eq!(request["messages"][0]["content"], "fixture system");
    assert_eq!(request["messages"][1]["content"], "fixture prompt");
    let requests = fs::read_to_string(p.cwd.join("all-requests")).unwrap();
    assert!(requests.contains("Authorization: Bearer physical-key"));
    assert!(requests.contains("X-Direct: physical"));
    assert!(requests.contains(r#"\"temperature\":0.3"#));
    assert!(requests.contains("Authorization: Bearer same-provider-key"));
    assert!(requests.contains("X-Direct: same-provider"));
    assert!(!requests.contains("must-not-cross-provider"));
}

#[test]
fn extension_provider_streams_tools_errors_and_usage_through_cli() {
    let p = Project::new("extension-stream");
    fs::write(p.cwd.join("note"), "hello").unwrap();
    let trace = p.cwd.join("stream-updates");
    fs::write(p.cwd.join("updates.mjs"), r#"
import {appendFileSync} from 'node:fs';
export default pi => pi.on('message_update', ({message, assistantMessageEvent}) => {
    if (assistantMessageEvent.type === 'text_end' && message.content[0].text?.startsWith('received image')) {
        assistantMessageEvent.partial.content[0].text += ' (edited)';
    }
    appendFileSync('stream-updates', JSON.stringify([assistantMessageEvent.type, message, assistantMessageEvent.partial])+'\n');
});
"#).unwrap();
    let extension = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/provider-stream.mjs"
    );
    let restored = p.cwd.join("image-session.jsonl");
    fs::write(&restored, concat!(
        "{\"type\":\"session\",\"version\":3,\"id\":\"image-session\",\"cwd\":\".\"}\n",
        "{\"type\":\"message\",\"id\":\"image\",\"parentId\":null,\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"image\",\"mimeType\":\"image/png\",\"data\":\"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAX+XDSwAAAABJRU5ErkJggg==\"}]}}\n"
    )).unwrap();
    for prompt in ["tool", "error", "throw", "check restored image"] {
        fs::write(&trace, "").unwrap();
        let session_args = if prompt == "check restored image" {
            vec!["--session", restored.to_str().unwrap()]
        } else {
            vec!["--no-session"]
        };
        let output = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(session_args)
            .args([
                "--mode",
                "json",
                "-e",
                extension,
                "-e",
                "updates.mjs",
                "--provider",
                "scripted",
                "--model",
                "demo",
                "--tools",
                "read",
                prompt,
            ])
            .current_dir(&p.cwd)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("PI_CODING_AGENT_DIR", &p.agent)
            .output()
            .unwrap();
        let events: Vec<_> = std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|s| json::parse(s).unwrap())
            .collect();
        let last = events
            .iter()
            .rev()
            .find(|e| e["type"] == "message_end")
            .unwrap_or_else(|| panic!("{}", String::from_utf8_lossy(&output.stderr)));
        let assistant = &last["message"];
        let observed = fs::read_to_string(&trace).unwrap();
        let observed: Vec<_> = observed
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect();
        assert_eq!(
            observed.len(),
            events
                .iter()
                .filter(|event| event["type"] == "message_update")
                .count()
        );
        for update in observed {
            assert_eq!(update[1], update[2]);
            assert_eq!(update[1]["provider"], "scripted");
            assert_eq!(update[1]["usage"]["totalTokens"], 14);
            assert!(update[1]["content"].is_array());
        }
        if prompt == "tool" {
            assert_eq!(assistant["content"][0]["text"], "Read hello");
            assert_eq!(assistant["usage"]["totalTokens"], 14);
            assert!(assistant["usage"]["cost"]["total"].as_f64().unwrap() > 0.0);
            let updates: Vec<_> = events
                .iter()
                .filter(|event| event["type"] == "message_update")
                .collect();
            for update in &updates {
                assert!(!update.has_key("message"));
                assert!(!update["assistantMessageEvent"].has_key("partial"));
                assert_eq!(update["usage"]["totalTokens"], 14);
            }
            let tool_start = updates
                .iter()
                .find(|event| event["assistantMessageEvent"]["type"] == "toolcall_start")
                .unwrap();
            assert_eq!(tool_start["assistantMessageEvent"]["id"], "read-one");
            assert_eq!(tool_start["assistantMessageEvent"]["toolName"], "read");
            assert!(
                events
                    .iter()
                    .any(|e| e["assistantMessageEvent"]["type"] == "toolcall_delta")
            );
            assert!(
                events
                    .iter()
                    .any(|e| e["assistantMessageEvent"]["type"] == "text_delta"
                        && e["assistantMessageEvent"]["delta"] == "Read hello")
            );
            assert!(
                events
                    .iter()
                    .any(|e| e["type"] == "tool_execution_end" && e["toolName"] == "read")
            );
        } else if prompt == "check restored image" {
            assert_eq!(
                assistant["content"][0]["text"],
                "received image placeholder (edited)"
            );
            let saved = fs::read_to_string(&restored).unwrap();
            assert!(
                saved
                    .lines()
                    .filter_map(|line| json::parse(line).ok())
                    .any(|entry| {
                        entry["type"] == "message"
                            && entry["message"]["role"] == "assistant"
                            && entry["message"]["content"][0]["text"]
                                == "received image placeholder (edited)"
                    })
            );
        } else {
            assert_eq!(assistant["stopReason"], "error");
            if prompt == "error" {
                assert_eq!(assistant["content"][0]["text"], "partial");
                assert_eq!(assistant["errorMessage"], "provider reported failure");
            } else {
                assert_eq!(assistant["errorMessage"], "synchronous fixture failure");
            }
        }
    }
}
#[test]
fn extension_provider_registration_selects_and_updates_a_native_transport() {
    let p = Project::new("extension-provider");
    p.enable_node();
    let ext = p.cwd.join("provider.mjs");
    fs::write(&ext,r#"import assert from "node:assert/strict";
    export default pi => {
        const model = {id:"tiny",name:"Tiny",reasoning:false,input:["text"],cost:{input:0,output:0,cacheRead:0,cacheWrite:0},contextWindow:4096,maxTokens:128};
        const register = n => pi.registerProvider("fixture", {api:"openai-completions", baseUrl:"http://fixture.invalid/"+n,
            headers:{"X-Registration":n},apiKey:"$OPENROUTER_API_KEY",models:[model]});
        register("first");
        pi.registerProvider("fixture-new",{api:"openai-completions",baseUrl:"http://fixture.invalid/new",apiKey:"$OPENROUTER_API_KEY",models:[{...model,id:"fresh-model"}]});
        pi.registerProvider("inherited-model",{models:[{...model,id:"seed",name:"Replacement"}]});
        let calls=0;
        pi.on("turn_end",(_event,ctx)=>{
            if (++calls===1) {
                const inherited = ctx.modelRegistry.find("inherited-model","seed");
                assert.equal(inherited.api,"anthropic-messages");
                assert.equal(inherited.baseUrl,"https://seed.fixture.invalid");
                assert.equal(inherited.name,"Replacement");
                assert.throws(() => pi.registerProvider("fixture", {
                    streamSimple() { throw Error("invalid registration applied"); }
                }),/"api".*required/);
                pi.registerProvider("fixture", {
                    baseUrl:"http://fixture.invalid/second",headers:{"X-Registration":"second"}
                });
                const config=ctx.modelRegistry.getRegisteredProviderConfig("fixture");
                assert.equal(config.streamSimple,undefined);
                if (config.models[0].id!=="tiny" || !ctx.modelRegistry.getRegisteredProviderIds().includes("fixture"))
                    throw Error("updated provider omitted prior registration");
            } else pi.unregisterProvider("fixture");
        });
    };"#).unwrap();
    fs::write(p.agent.join("models.json"),r#"{"providers":{
        "fixture":{"api":"openai-completions","baseUrl":"http://fixture.invalid/restored","apiKey":"disk","models":[{"id":"disk-only"}]},
        "inherited-model":{"apiKey":"disk","models":[{"id":"seed","api":"anthropic-messages","baseUrl":"https://seed.fixture.invalid"}]}
    }}"#).unwrap();
    let list = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["-e", ext.to_str().unwrap(), "--list-models", "fixture"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .env("OPENROUTER_API_KEY", "fixture")
        .env("HOME", &p.dir)
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    assert!(
        list.status.success(),
        "{}",
        String::from_utf8_lossy(&list.stderr)
    );
    let rows = String::from_utf8(list.stdout).unwrap();
    assert!(
        rows.contains("tiny") && rows.contains("fresh-model") && !rows.contains("disk-only"),
        "{rows}"
    );
    fs::write(p.dir.join("curl"), r#"#!/bin/sh
cat > request
endpoint=
for arg do case "$arg" in http://fixture.invalid/*) endpoint=$arg;; esac; done
[ -n "$endpoint" ] || exit 1
echo "$endpoint" >> endpoints
segment=${endpoint#http://fixture.invalid/}
cp request "request-${segment%%/*}"
if [ "$(wc -l < endpoints)" -ge 3 ]; then printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"id":"call","type":"function","function":{"name":"bash","arguments":"{\"command\":\"true\"}"},"index":0}]},"finish_reason":"tool_calls"}]}'
fi
"#).unwrap();
    let req = p.request(&[
        "-e",
        ext.to_str().unwrap(),
        "--provider",
        "fixture",
        "--model",
        "tiny",
        "run",
    ]);
    assert_eq!(req["model"], "tiny");
    for (phase, key) in [
        ("first", "fixture"),
        ("second", "fixture"),
        ("restored", "disk"),
    ] {
        let config = fs::read_to_string(p.cwd.join(format!("request-{phase}"))).unwrap();
        assert!(config.contains(&format!("Authorization: Bearer {key}")));
        if phase != "restored" {
            assert!(config.contains(&format!("X-Registration: {phase}")));
        }
    }
    assert_eq!(
        fs::read_to_string(p.cwd.join("endpoints")).unwrap(),
        "http://fixture.invalid/first/chat/completions\nhttp://fixture.invalid/second/chat/completions\nhttp://fixture.invalid/restored/chat/completions\n"
    );
}
#[test]
fn extension_tool_catalog_reports_schema_exposure_and_source() {
    let p = Project::new("extension-tool-info");
    p.enable_node();
    let ext = p.cwd.join("tools.ts");
    fs::write(&ext,r#"import {writeFileSync} from "node:fs";
        export default pi=>{
          for (const [name,exposure] of [["manual","direct"],["secret","hidden"],["lookup","deferred"]]) {
            pi.registerTool({name,description:"inspect",parameters:{type:"object",properties:{id:{type:"string"}}},
              defaultActive:false,exposure,namespace:{name:"records"},annotations:{readOnlyHint:true},
              promptGuidelines:["Supply an id"],execute(){return {content:[]}}});
          }
          pi.on("session_start",()=>{
            const all=pi.getAllTools();
            const first=all.find(t=>t.name==="manual");
            if(first) first.annotations.readOnlyHint=false;
            writeFileSync("tool-info",JSON.stringify({all:pi.getAllTools(),active:pi.getActiveTools()}));
          });
        };"#).unwrap();
    let read = || json::parse(&fs::read_to_string(p.cwd.join("tool-info")).unwrap()).unwrap();
    p.request(&["-e", ext.to_str().unwrap(), "catalog"]);
    let view = read();
    let all = &view["all"];
    let tool = |name: &str| all.members().find(|t| t["name"] == name).unwrap();
    assert_eq!(
        tool("read")["sourceInfo"],
        json::object! {path:"builtin:read",source:"builtin",scope:"temporary",origin:"top-level"}
    );
    assert_eq!(
        tool("read")["promptGuidelines"][0],
        "Use read to examine files instead of cat or sed."
    );
    assert_eq!(tool("lookup")["exposure"], "deferred");
    assert_eq!(
        tool("manual")["parameters"]["properties"]["id"]["type"],
        "string"
    );
    assert_eq!(tool("secret")["namespace"]["name"], "records");
    assert_eq!(tool("manual")["annotations"]["readOnlyHint"], true);
    assert_eq!(tool("secret")["annotations"]["readOnlyHint"], true);
    assert_eq!(tool("manual")["sourceInfo"]["path"], ext.to_str().unwrap());
    assert_eq!(tool("codemode")["exposure"], "model-only");
    assert_eq!(
        tool("tool_search")["sourceInfo"]["path"],
        "builtin:tool-search"
    );
    assert!(
        view["active"]
            .members()
            .all(|n| n != "manual" && n != "secret" && n != "lookup" && n != "find")
    );
    assert!(tool("find")["parameters"].is_object());
    assert_eq!(
        tool("powershell")["sourceInfo"]["path"],
        "builtin:powershell"
    );
    p.request(&[
        "-e",
        ext.to_str().unwrap(),
        "--tools",
        "manual,read",
        "catalog",
    ]);
    let filtered = read();
    assert_eq!(
        filtered["all"]
            .members()
            .map(|t| t["name"].clone())
            .collect::<Vec<_>>(),
        vec![json::JsonValue::from("read"), "manual".into()]
    );
}
#[test]
fn extension_turn_end_links_persisted_messages_and_controls_continuation() {
    let p = Project::new("extension-turn-end");
    p.enable_node();
    fs::write(p.dir.join("curl"), r#"#!/usr/bin/env python3
import json,sys
from pathlib import Path
raw = sys.stdin.read()
Path("request").write_text(raw)
count = Path("provider-turn")
n = int(count.read_text()) + 1 if count.exists() else 1
count.write_text(str(n))
if n == 1:
    message = {"role":"assistant","tool_calls":[{"id":"call1","type":"function","function":{"name":"bash","arguments":json.dumps({"command":"echo boundary-tool"})}}]}
else:
    message = {"role":"assistant","content":"done"}
for index, call in enumerate(message.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta":message,"finish_reason":"tool_calls" if n == 1 else "stop"}]}) + "\n")
"#).unwrap();
    let ext = p.cwd.join("boundary.mjs");
    fs::write(&ext,r#"
        import {appendFileSync} from "node:fs";
        export default pi => {
            pi.on("agent_start", () => appendFileSync("starts","1"));
            pi.on("turn_end", (event,ctx) => {
                const assistant = ctx.sessionManager.getEntry(event.messageEntryId);
                if (assistant?.message.role !== "assistant" || event.outcome !== "completed") throw Error("missing assistant entry");
                if (event.turnIndex === 0) {
                    const id = event.toolResultEntryIds[0];
                    const tool = ctx.sessionManager.getEntry(id);
                    if (tool.message.toolCallId !== "call1" || event.toolResults[0].toolCallId !== tool.message.toolCallId) throw Error("missing tool entry");
                    return {entries:[{type:"context_edit",targetId:id,replacement:{content:"reviewed tool output"}}]};
                }
                if(event.turnIndex===1) return {entries:[{type:"custom_message",customType:"task",content:"one more turn",display:false}],continue:true};
            });
            pi.on("turn_end", event => appendFileSync("turns",JSON.stringify([event.turnIndex,event.continue,
                event.context.canContinue,event.context.contextMessages.at(-1).content,event.toolResultEntryIds.length])+"\n"));
        }
    "#).unwrap();
    let req = p.request(&["-e", ext.to_str().unwrap(), "--tools", "bash", "check"]);
    assert_eq!(fs::read_to_string(p.cwd.join("starts")).unwrap(), "1");
    let turns = fs::read_to_string(p.cwd.join("turns")).unwrap();
    let turns = turns
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(turns.len(), 3);
    assert_eq!(turns[0][0], 0);
    assert_eq!(turns[0][3][0]["text"], "reviewed tool output");
    assert_eq!(turns[0][4], 1);
    assert_eq!(turns[1], json::array![1, true, true, "one more turn", 0]);
    assert_eq!(turns[2][0], 2);
    assert_eq!(turns[2][2], false);
    assert_eq!(
        req["messages"].members().last().unwrap()["content"],
        json::array![json::object! {type:"text",text:"one more turn"}]
    );
}
#[test]
fn extension_turn_end_observes_error_and_preserves_terminal_decision() {
    let p = Project::new("extension-turn-error");
    p.enable_node();
    let ext = p.cwd.join("watch.mjs");
    fs::write(&ext,r#"
        import {appendFileSync} from "node:fs";
        export default pi => pi.on("turn_end", (event,ctx)=>{
            const entry=ctx.sessionManager.getEntry(event.messageEntryId);
            appendFileSync("failed-turns",JSON.stringify([event.turnIndex,event.outcome,entry.message.stopReason,event.toolResultEntryIds])+"\n");
            return {entries:[{type:"custom_message",customType:"fallback",display:false,content:"replacement"}],continue:true};
        });
    "#).unwrap();
    fs::write(
        p.dir.join("curl"),
        r#"#!/bin/sh
cat > request
printf 'data: %s\n\n' '{"choices":[{"finish_reason":"content_filter","delta":{"content":"error"}}]}'
"#,
    )
    .unwrap();
    let session = p.cwd.join("run.jsonl");
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["-p", "-e"])
        .arg(ext)
        .arg("--session")
        .arg(&session)
        .arg("check")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &p.dir)
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .env("OPENROUTER_API_KEY", "fixture")
        .env("PATH", format!("{}:/usr/bin:/bin", p.dir.display()))
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert_eq!(
        fs::read_to_string(p.cwd.join("failed-turns"))
            .unwrap()
            .trim(),
        r#"[0,"error","error",[]]"#
    );
    let entries = fs::read_to_string(session).unwrap();
    assert!(
        entries
            .lines()
            .map(|line| json::parse(line).unwrap())
            .any(|e| e["customType"] == "fallback")
    );
}

#[test]
fn extension_before_settle_projects_drafts_and_continues_once() {
    let p = Project::new("extension-before-settle");
    p.enable_node();
    let ext = p.cwd.join("boundary.mjs");
    fs::write(&ext,r#"
        import {appendFileSync,writeFileSync} from "node:fs";
        export default pi => {
            let attempt = 0;
            pi.on("agent_before_settle", (event,ctx) => {
                ++attempt;
                if (event.outcome !== "completed" || event.continue || event.entries.length || event.context.canContinue)
                    throw Error("unexpected initial boundary");
                if (attempt === 1) {
                    const targetId = ctx.sessionManager.getEntries().find(e=>e.message?.role==="user").id;
                    return {continue:true,entries:[
                        {type:"custom",customType:"marker",data:42},
                        {type:"context_edit",targetId,replacement:{content:"revised question"}},
                        {type:"custom_message",customType:"next",display:false,content:"review once"}
                    ]};
                }
                return {entries:[{type:"compaction",firstKeptEntryId:null,summary:"finished review",details:{checked:true}}]};
            });
            pi.on("agent_before_settle", event => {
                appendFileSync("boundary-events",JSON.stringify({outcome:event.outcome,canContinue:event.context.canContinue,
                    continuation:event.continue,roles:event.context.contextMessages.map(m=>m.role),
                    last:event.context.llmMessages.at(-1),drafts:event.entries.length,
                    projected:event.context.contextEntries.some(e=>e.sourceEntry.customType==="marker" && !e.messages.length)})+"\n");
            });
            pi.on("agent_settled", (_,ctx) => writeFileSync("boundary-transcript", JSON.stringify(ctx.sessionManager.getEntries())));
        }
    "#).unwrap();
    let request = p.request(&["-e", ext.to_str().unwrap(), "original question"]);
    let messages = &request["messages"];
    assert_eq!(messages[1]["content"], "revised question");
    assert_eq!(messages[messages.len() - 1]["content"], json::array![json::object! {type:"text",text:"review once"}]);
    let events = fs::read_to_string(p.cwd.join("boundary-events")).unwrap();
    let events = events
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["drafts"], 3);
    assert_eq!(events[0]["canContinue"], true);
    assert_eq!(events[0]["continuation"], true);
    assert_eq!(events[0]["last"]["role"], "user");
    assert_eq!(events[0]["last"]["content"][0]["text"], "review once");
    assert_eq!(events[0]["projected"], true);
    assert_eq!(events[1]["drafts"], 1);
    assert_eq!(events[1]["canContinue"], true);
    assert_eq!(events[1]["continuation"], false);
    assert_eq!(
        events[1]["roles"],
        json::array!["system", "compactionSummary"]
    );
    let transcript =
        json::parse(&fs::read_to_string(p.cwd.join("boundary-transcript")).unwrap()).unwrap();
    let checkpoint = transcript.members().last().unwrap();
    assert_eq!(checkpoint["fromHook"], true);
    assert_eq!(checkpoint["firstKeptEntryId"], checkpoint["id"]);
    assert_eq!(checkpoint["details"]["checked"], true);
    assert!(checkpoint["tokensBefore"].as_u64().is_some());
    assert_eq!(
        transcript
            .members()
            .filter(|e| e["type"] == "custom" && e["data"] == 42)
            .count(),
        1
    );
    assert_eq!(
        transcript
            .members()
            .filter(|e| e["message"]["role"] == "assistant")
            .count(),
        2
    );
}

#[test]
fn an_extension_that_continues_on_failure_cannot_restart_the_truncated_call_bound() {
    let p = Project::new("truncated-bound-continuations");
    p.enable_node();
    // Every reply cuts off mid tool call, and every request leaves a line to count.
    let curl = p.dir.join("curl");
    fs::write(
        &curl,
        "#!/bin/sh\ncat > /dev/null\necho . >> requests\nprintf 'data: %s\\n\\n' \
         '{\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"partial\",\"type\":\"function\",\
         \"function\":{\"name\":\"write\",\"arguments\":\"{\\\"path\\\":\\\"never\\\"}\"}}]},\
         \"finish_reason\":\"length\"}]}'\nprintf 'data: [DONE]\\n\\n'\n",
    )
    .unwrap();
    fs::set_permissions(&curl, fs::Permissions::from_mode(0o700)).unwrap();
    let ext = p.cwd.join("continue.mjs");
    fs::write(
        &ext,
        r#"
        import {appendFileSync} from "node:fs";
        export default pi => {
            let continues = 0;
            pi.on("agent_before_settle", event => {
                if (event.outcome !== "error" || continues >= 3) return;
                ++continues;
                appendFileSync("continued", ".");
                return {continue:true,entries:[
                    {type:"custom_message",customType:"again",display:false,content:"try again"}
                ]};
            });
        };
    "#,
    )
    .unwrap();
    // Not `request`: refusing the cut-off calls is the correct outcome, and it exits non-zero.
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--no-session", "-p", "-e", ext.to_str().unwrap(), "go"])
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", p.dir.display()))
        .env("HOME", &p.dir)
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .env("OPENROUTER_API_KEY", "fixture")
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr).to_string()
        + &String::from_utf8_lossy(&out.stdout);
    assert!(
        said.contains("three times in a row"),
        "the run ended for some other reason: {said}"
    );
    // The stub runs in the agent's cwd, and a missing file must fail rather than count zero.
    const MAX: usize = 3; // MAX_TRUNCATED_CALL_ATTEMPTS
    let count = fs::read_to_string(p.cwd.join("requests"))
        .expect("the provider stub never ran")
        .lines()
        .count();
    assert!(count > 0, "no provider request was recorded");
    // Three continuations must actually have been requested, or the request count below would
    // be bounded by an extension that never ran rather than by the fix.
    let continued = fs::read_to_string(p.cwd.join("continued")).unwrap_or_default().len();
    assert_eq!(continued, 3, "the extension did not continue three times");
    // The bound is three consecutive cut-off replies. The first run spends all three, and each
    // continuation then costs exactly one more request before the carried count refuses it: six.
    // Were the count per `run_turns` call, every continuation would start over and spend three of
    // its own, which is twelve (#126). A continuation still costs one request; see the issue.
    assert_eq!(
        count,
        MAX + 3,
        "the truncated-call bound restarted across continuations"
    );
    assert!(!p.cwd.join("never").exists(), "a cut-off call must never run");
}

#[test]
fn extension_before_settle_rejects_invalid_edits_and_unrunnable_continuations() {
    let p = Project::new("extension-before-settle-invalid");
    p.enable_node();
    let ext = p.cwd.join("boundary.mjs");
    fs::write(&ext,r#"
        import {writeFileSync} from "node:fs";
        export default pi=>{
            pi.on("agent_before_settle", () => ({continue:true,entries:[
                {type:"custom",customType:"discarded"},
                {type:"context_edit",targetId:"missing",replacement:null}
            ]}));
            pi.on("agent_before_settle", event => {
                if (event.entries.length !== 2 || event.context.canContinue)
                    throw Error("lost invalid entries or last valid preview");
                return {entries:[{type:"custom",customType:"kept"}]};
            });
            pi.on("agent_settled", (_,ctx) => writeFileSync("boundary-types",
                JSON.stringify(ctx.sessionManager.getEntries().filter(e=>e.type==="custom").map(e=>e.customType))));
        };
    "#).unwrap();
    p.request(&["-e", ext.to_str().unwrap(), "finish"]);
    assert_eq!(
        fs::read_to_string(p.cwd.join("boundary-types")).unwrap(),
        r#"["kept"]"#
    );
}

#[test]
fn extension_mcp_servers_register_replace_and_withdraw_during_a_session() {
    let p = Project::new("extension-mcp-servers");
    p.enable_node();
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    let server = |tool: &str| json::object! {command:"python3",args:[peer],exposure:"direct",env:{MCP_FIXTURE_NAME:tool}};
    fs::write(
        p.agent.join("mcp.json"),
        json::object! {mcpServers:{from_file:server("fixed")}}.dump(),
    )
    .unwrap();
    fs::write(p.cwd.join("config"), server("startup").dump()).unwrap();
    let extension = p.dir.join("register.mjs");
    fs::write(&extension,r#"import {readFileSync,writeFileSync} from "node:fs";
        export default pi => {
            const cfg=JSON.parse(readFileSync("config","utf8"));
            pi.registerMcpServer("from-file",cfg);
            pi.registerMcpServer("kept",cfg);
            pi.registerMcpServer("replace",cfg);
            pi.registerMcpServer("drop",cfg);
            const copy=pi.getMcpServers(); copy[1].config.env.MCP_FIXTURE_NAME="mutated";
            if(pi.getMcpServers()[1].config.env.MCP_FIXTURE_NAME!=="startup") throw Error("mutable listing");
            try { pi.registerMcpServer("from_file",cfg); throw Error("missing clash"); }
            catch(e){if(!String(e).includes("conflicts with")) throw e;}
            try { pi.registerMcpServer("bad",{url:"https://example.invalid",oauth:{callbackPort:-1}}); throw Error("missing validation"); }
            catch(e){if(!String(e).includes("oauth.callbackPort must be a port number")) throw e;}
            const changes=[];
            pi.on("mcp_servers_change",(event,ctx)=>{
                if(!ctx.cwd) throw Error("missing context");
                changes.push(event.servers.map(s=>s.name)); writeFileSync("mcp-changes",JSON.stringify(changes));
            });
            pi.on("session_start",()=>{
                pi.unregisterMcpServer("drop");
                cfg.env.MCP_FIXTURE_NAME="replacement"; pi.registerMcpServer("replace",cfg);
                cfg.env.MCP_FIXTURE_NAME="later"; pi.registerMcpServer("added",cfg);
                writeFileSync("registrations",JSON.stringify(pi.getMcpServers()));
            });
        }"#).unwrap();
    let foreign = p.dir.join("foreign.mjs");
    fs::write(&foreign,r#"export default pi=>{
        const kept=pi.getMcpServers().find(s=>s.name==="kept"); if(!kept) throw Error("missing owner");
        pi.unregisterMcpServer("kept");
        try{pi.registerMcpServer("kept",kept.config);throw Error("expected ownership error");}
        catch(e){if(!String(e).includes("already registered by extension"))throw e;}
    }"#).unwrap();
    let request = p.request(&[
        "-e",
        extension.to_str().unwrap(),
        "-e",
        foreign.to_str().unwrap(),
        "--no-builtin-tools",
        "check registrations",
    ]);
    let names = request["tools"]
        .members()
        .filter_map(|v| v["function"]["name"].as_str())
        .filter(|name| name.starts_with("mcp__"))
        .collect::<Vec<_>>();
    assert!(names.contains(&"mcp__from_file__fixed"), "{names:?}");
    assert!(names.contains(&"mcp__kept__startup"), "{names:?}");
    assert!(names.contains(&"mcp__replace__replacement"), "{names:?}");
    assert!(names.contains(&"mcp__added__later"), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with("mcp__drop__")
        || *n == "mcp__replace__startup"
        || *n == "mcp__from_file__startup"));
    let changes = json::parse(&fs::read_to_string(p.cwd.join("mcp-changes")).unwrap()).unwrap();
    assert_eq!(changes.len(), 3);
    assert!(changes[2].members().any(|n| n == "added"));
    let saved = json::parse(&fs::read_to_string(p.agent.join("mcp.json")).unwrap()).unwrap();
    assert_eq!(saved["mcpServers"].len(), 1);
    assert!(!p.cwd.join(".pi/mcp.json").exists());
}
#[test]
fn extension_loads_multifile_typescript_packages() {
    let p = Project::new("extension-source-imports");
    p.enable_node();
    let package = p.cwd.join("node_modules/example-extension");
    fs::create_dir_all(package.join("lib")).unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"type":"module","pi":{"extensions":["entry.ts"]}}"#,
    )
    .unwrap();
    fs::write(
        package.join("entry.ts"),
        r#"
        import {writeFileSync} from "node:fs";
        import {names} from "./lib";
        import explicit from "./explicit.mjs";
        import cjs from "./common.cjs";
        import {choice} from "./prefer.js";
        export default function(pi) {
            pi.on("session_start", () => writeFileSync("package-loaded",
                JSON.stringify([names, explicit, cjs, choice])));
        }
    "#,
    )
    .unwrap();
    fs::write(
        package.join("lib/index.ts"),
        r#"import {Answer} from "./answer"; export const names = Answer.Yes;"#,
    )
    .unwrap();
    fs::write(
        package.join("lib/answer.ts"),
        r#"export enum Answer { Yes = "enum" }"#,
    )
    .unwrap();
    fs::write(package.join("explicit.mts"), r#"export default "mts";"#).unwrap();
    fs::write(
        package.join("common.cts"),
        r#"const value: string = "cts"; module.exports = value;"#,
    )
    .unwrap();
    fs::write(
        package.join("prefer.js"),
        r#"export const choice = "native";"#,
    )
    .unwrap();
    fs::write(
        package.join("prefer.ts"),
        r#"export const choice = "shadowed";"#,
    )
    .unwrap();
    let local = p.cwd.join("unpacked-extension");
    for directory in [&package, &local] {
        if directory == &local {
            fs::rename(&package, &local).unwrap();
        }
        p.request(&["-e", directory.to_str().unwrap(), "check package"]);
        let marker = p.cwd.join("package-loaded");
        let result = fs::read_to_string(&marker).unwrap();
        assert_eq!(result, r#"["enum","mts","cts","native"]"#);
        fs::remove_file(marker).unwrap();
    }
}

#[test]
fn custom_prompt_context_order_and_append_file() {
    let p = Project::new("context");
    fs::write(p.agent.join("AGENTS.md"), "global-ctx").unwrap();
    fs::write(p.dir.join("project/CLAUDE.md"), "parent-ctx").unwrap();
    fs::write(p.cwd.join("AGENTS.override.md"), "nested-ctx").unwrap();
    fs::write(p.cwd.join("AGENTS.md"), "shadowed-ctx").unwrap();
    fs::write(p.cwd.join("extra.md"), "\u{feff}extra instructions").unwrap();
    let req = p.request(&[
        "--system-prompt",
        "You are Exact.",
        "--append-system-prompt",
        "extra.md",
        "--append-system-prompt",
        "second",
        "hello",
    ]);
    let system = req["messages"][0]["content"].as_str().unwrap();
    assert!(system.starts_with("You are Exact.\n\n<addendum>\nextra instructions\n\nsecond\n</addendum>\n\n<project_context>"));
    assert!(system.find("global-ctx").unwrap() < system.find("parent-ctx").unwrap());
    assert!(system.find("parent-ctx").unwrap() < system.find("nested-ctx").unwrap());
    assert!(!system.contains("shadowed-ctx"));
    assert!(system.ends_with(&format!(
        "<cwd>\n{}\n</cwd>",
        p.cwd.canonicalize().unwrap().display()
    )));
}
#[test]
fn shell_tool_sees_the_current_model_and_session() {
    let p = Project::new("shell-session-environment");
    let arguments = json::object! {command:r#"printf '%s\n' "$PI_SESSION_ID" "${PI_SESSION_FILE-unset}" "$PI_PROVIDER" "$PI_MODEL" "$PI_REASONING_LEVEL" "$AI_AGENT" "$PI_CODING_AGENT""#};
    let call =
        json::object! {id:"sh","type":"function",function:{name:"bash",arguments:arguments.dump()}};
    fs::write(p.cwd.join("call"), chat_sse::tool_calls(vec![call.clone()])).unwrap();
    fs::write(
        p.dir.join("curl"),
        r#"#!/bin/sh
if [ -f first-call ]; then
    cat > request
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    cat > first-call
    cat call
fi
"#,
    )
    .unwrap();
    let req = p.request(&["--tools", "bash", "--thinking", "low", "run"]);
    let result = req["messages"]
        .members()
        .find(|m| m["role"] == "tool")
        .unwrap();
    let fields: Vec<_> = result["content"].as_str().unwrap().lines().collect();
    assert_eq!(fields.len(), 7);
    assert!(!fields[0].is_empty());
    assert_eq!(fields[1], "unset");
    assert_eq!(fields[2], "openrouter");
    assert_eq!(fields[3], req["model"].as_str().unwrap());
    assert_eq!(fields[4], "low");
    assert_eq!(&fields[5..], ["pi", "true"]);
}

#[test]
fn powershell_is_opt_in_and_reports_the_windows_requirement() {
    let p = Project::new("powershell");
    let default = p.request(&["hello"]);
    assert!(
        default["tools"]
            .members()
            .all(|t| t["function"]["name"] != "powershell")
    );
    fs::write(p.dir.join("curl"), r#"#!/bin/sh
if [ -f first-call ]; then
    cat > request
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    cat > first-call
    printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"id":"ps","type":"function","function":{"name":"powershell","arguments":"{\"command\":\"Write-Output hi\"}"},"index":0}]},"finish_reason":"tool_calls"}]}'
fi
"#).unwrap();
    let req = p.request(&["--tools", "powershell", "run"]);
    assert_eq!(req["tools"].len(), 1);
    assert_eq!(req["tools"][0]["function"]["name"], "powershell");
    let prompt = req["messages"][0]["content"].as_str().unwrap();
    assert!(prompt.contains("- powershell: Execute PowerShell commands"));
    assert!(req["messages"].members().any(|m| m["role"] == "tool"
        && m["content"] == "The powershell tool is only available on Windows."));
}

#[test]
fn tool_selection_and_context_opt_out() {
    let p = Project::new("tools");
    fs::write(p.agent.join("AGENTS.md"), "global-ctx").unwrap();
    let req = p.request(&["--no-context-files", "--no-tools", "hello"]);
    let system = req["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("<tools>\n(none)\n"));
    assert!(system.contains("Show file paths clearly"));
    assert!(!system.contains("<project_context>"));
    assert!(!system.contains("Use bash for file operations"));
}
#[test]
fn startup_migrates_managed_binaries_without_replacing_installed_copies() {
    let p = Project::new("legacy-binaries");
    let tools = p.agent.join("tools");
    let bin = p.agent.join("bin");
    fs::create_dir(&tools).unwrap();
    fs::create_dir(&bin).unwrap();
    for name in ["fd", "rg", "fd.exe", "rg.exe", "custom"] {
        fs::write(tools.join(name), name).unwrap();
    }
    fs::write(bin.join("rg"), "installed").unwrap();

    for expect_notice in [true, false] {
        let output = p.run(&["--help"]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(stdout.contains("Migrated managed binaries"), expect_notice);
        for name in ["fd", "rg", "fd.exe", "rg.exe"] {
            assert!(!tools.join(name).exists());
            let expected = if name == "rg" { "installed" } else { name };
            assert_eq!(fs::read_to_string(bin.join(name)).unwrap(), expected);
        }
        assert_eq!(fs::read_to_string(tools.join("custom")).unwrap(), "custom");
    }
}

#[test]
fn legacy_commands_move_to_prompts_before_discovery() {
    let p = Project::new("legacy-commands");
    let shared = p.dir.join("shared");
    fs::create_dir(&shared).unwrap();
    fs::write(shared.join("global.md"), "Global prompt").unwrap();
    std::os::unix::fs::symlink(&shared, p.agent.join("commands")).unwrap();
    let project = p.cwd.join(".pi");
    fs::remove_dir(project.join("prompts")).unwrap();
    fs::create_dir(project.join("commands")).unwrap();
    fs::write(project.join("commands/local.md"), "Project prompt").unwrap();

    let output = p.run(&["--approve", "/local"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Migrated Global commands/ → prompts/"));
    assert!(stdout.contains("Migrated Project commands/ → prompts/"));
    assert_eq!(
        p.request_payload()["messages"][1]["content"][0]["text"],
        "Project prompt"
    );
    assert!(p.agent.join("prompts").is_symlink());
    assert!(!p.agent.join("commands").exists());
    assert!(!project.join("commands").exists());

    fs::create_dir(p.agent.join("commands")).unwrap();
    fs::write(p.agent.join("commands/global.md"), "Keep this copy").unwrap();
    let output = p.run(&["/global"]);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("Migrated"));
    assert_eq!(
        p.request_payload()["messages"][1]["content"][0]["text"],
        "Global prompt"
    );
    assert_eq!(
        fs::read_to_string(p.agent.join("commands/global.md")).unwrap(),
        "Keep this copy"
    );
}

#[test]
fn project_trust_controls_prompt_discovery_and_templates() {
    let p = Project::new("trust");
    fs::write(p.agent.join("SYSTEM.md"), "global-system").unwrap();
    fs::write(p.cwd.join(".pi/SYSTEM.md"), "project-system").unwrap();
    fs::write(
        p.cwd.join(".pi/prompts/review.md"),
        "---\ndescription: review\n---\nReview $1 and ${@:2}",
    )
    .unwrap();
    let query = "/review 'first file' second third";
    let untrusted = p.request(&[query]);
    assert!(
        untrusted["messages"][0]["content"]
            .as_str()
            .unwrap()
            .starts_with("global-system")
    );
    assert_eq!(untrusted["messages"][1]["content"][0]["text"], query);
    let trusted = p.request(&["--approve", query]);
    assert!(
        trusted["messages"][0]["content"]
            .as_str()
            .unwrap()
            .starts_with("project-system")
    );
    assert_eq!(
        trusted["messages"][1]["content"][0]["text"],
        "Review first file and second third"
    );
    let unicode = p.request(&["--approve", "/review\u{feff}first\u{85}file\u{feff}second"]);
    assert_eq!(
        unicode["messages"][1]["content"][0]["text"],
        "Review first\u{85}file and second"
    );
    let disabled = p.request(&["--approve", "--no-prompt-templates", query]);
    assert_eq!(disabled["messages"][1]["content"][0]["text"], query);
    let explicit = p.request(&[
        "--no-prompt-templates",
        "--prompt-template",
        ".pi/prompts/review.md",
        query,
    ]);
    assert_eq!(
        explicit["messages"][1]["content"][0]["text"],
        "Review first file and second third"
    );
}

#[test]
fn skills_use_yaml_metadata_xml_escaping_and_explicit_invocation() {
    let p = Project::new("skills");
    let public = p.agent.join("skills/check");
    let hidden = p.cwd.join(".pi/skills/private");
    fs::create_dir_all(&public).unwrap();
    fs::create_dir_all(&hidden).unwrap();
    fs::write(public.join("SKILL.md"),"---\r\nname: check\r\ndescription: >-\r\n  review & check\r\n  <examples>\r\n---\r\nUse the reference file.\r\n").unwrap();
    fs::write(hidden.join("SKILL.md"),"---\nname: private\ndescription: Private procedure\ndisable-model-invocation: true\n---\nRun the private check.").unwrap();
    let req = p.request(&["--approve", "--tools", "bash", "/skill:private target"]);
    let system = req["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("Use bash to load a skill's file"));
    assert!(system.contains("<description>review &amp; check &lt;examples&gt;</description>"));
    assert!(!system.contains("Private procedure"));
    let message = req["messages"][1]["content"][0]["text"].as_str().unwrap();
    assert!(message.starts_with("<skill name=\"private\" location=\""));
    assert!(message.ends_with("\n\nRun the private check.\n</skill>\n\ntarget"));
    let disabled = p.request(&["--no-skills", "/skill:check"]);
    assert_eq!(
        disabled["messages"][1]["content"][0]["text"],
        "/skill:check"
    );
    let explicit = p.request(&[
        "--no-skills",
        "--no-tools",
        "--skill",
        public.to_str().unwrap(),
        "/skill:check",
    ]);
    assert!(
        explicit["messages"][1]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Use the reference file.")
    );
    assert!(
        !explicit["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("<skills>")
    );
}

#[test]
fn nearest_remembered_trust_decision_controls_project_configuration() {
    let p = Project::new("remembered");
    let cwd = p.cwd.canonicalize().unwrap();
    let parent = cwd.parent().unwrap();
    fs::write(p.agent.join("SYSTEM.md"), "global").unwrap();
    fs::write(cwd.join(".pi/SYSTEM.md"), "local").unwrap();
    let mut trust = json::JsonValue::new_object();
    trust[parent.to_str().unwrap()] = true.into();
    fs::write(p.agent.join("trust.json"), trust.dump()).unwrap();
    let prefix = |args: &[&str]| {
        p.request(args)["messages"][0]["content"]
            .as_str()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .to_owned()
    };
    assert_eq!(prefix(&["hello"]), "local");
    assert_eq!(prefix(&["--no-approve", "hello"]), "global");
    trust[cwd.to_str().unwrap()] = false.into();
    fs::write(p.agent.join("trust.json"), trust.dump()).unwrap();
    assert_eq!(prefix(&["hello"]), "global");
}

#[test]
fn broken_template_frontmatter_leaves_the_command_unexpanded() {
    let p = Project::new("yaml");
    fs::write(
        p.cwd.join(".pi/prompts/broken.md"),
        "---\ndescription: [unterminated\n---\nIncorrect body",
    )
    .unwrap();
    assert_eq!(
        p.request(&["--approve", "/broken"])["messages"][1]["content"][0]["text"],
        "/broken"
    );
}

#[test]
fn optional_search_tools_execute_through_provider_loop() {
    let p = Project::new("search");
    let data = p.cwd.join("data");
    fs::create_dir_all(data.join("src")).unwrap();
    fs::write(data.join("src/a.rs"), "first\nNeedle.\nthird").unwrap();
    fs::write(data.join("skip.rs"), "excluded").unwrap();
    fs::write(data.join(".ignore"), "skip.rs\n").unwrap();
    let calls=[("ls",json::object!{path:"@data",limit:1}),("find",json::object!{path:"@data",pattern:"*.rs",limit:1}),("grep",json::object!{path:"@data",pattern:"needle.",ignoreCase:true,literal:true,context:1,limit:1,glob:"*.rs"})].into_iter().enumerate().map(|(i,(name,args))|json::object!{id:format!("call{i}"),"type":"function",function:json::object!{name:name,arguments:args.dump()}}).collect::<Vec<_>>();
    fs::write(p.cwd.join("calls"), chat_sse::tool_calls(calls)).unwrap();
    fs::write(p.dir.join("curl"),"#!/bin/sh\nset -eu\nif [ -f previous ]; then cat > request; printf 'data: %s\\n\\n' '{\"choices\":[{\"delta\":{\"content\":\"done\"},\"finish_reason\":\"stop\"}]}'; else cat > previous; cat calls; fi\n").unwrap();
    let path = std::env::join_paths(
        std::iter::once(p.dir.clone())
            // The mock curl only serves the provider. Use the host's installed search binaries.
            .chain(std::env::home_dir().map(|home| home.join(".pi/agent/bin")))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args([
            "--mode",
            "json",
            "--no-session",
            "--tools",
            "ls,find,grep",
            "inspect",
        ])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("OPENROUTER_API_KEY", "fixture")
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .env("HOME", &p.dir)
        .env("PATH", path)
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let config = fs::read_to_string(p.cwd.join("request")).unwrap();
    let payload = json::parse(
        config
            .lines()
            .find_map(|s| s.strip_prefix("data-binary = "))
            .unwrap(),
    )
    .unwrap();
    let req = json::parse(payload.as_str().unwrap()).unwrap();
    let msgs = &req["messages"];
    assert_eq!(req["tools"].len(), 3);
    assert_eq!(
        msgs[3]["content"],
        ".ignore\n\n[1 entries limit reached. Use limit=2 for more]"
    );
    assert_eq!(
        msgs[4]["content"],
        "src/a.rs\n\n[1 results limit reached. Use limit=2 for more, or refine pattern]"
    );
    assert_eq!(
        msgs[5]["content"],
        "src/a.rs-1- first\nsrc/a.rs:2: Needle.\nsrc/a.rs-3- third\n\n[1 matches limit reached. Use limit=2 for more, or refine pattern]"
    );
    let events: Vec<_> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    for (name, key) in [
        ("ls", "entryLimitReached"),
        ("find", "resultLimitReached"),
        ("grep", "matchLimitReached"),
    ] {
        let result = events
            .iter()
            .find(|e| e["type"] == "tool_execution_end" && e["toolName"] == name)
            .unwrap();
        assert_eq!(result["result"]["details"][key], 1);
    }
}

#[test]
fn ignore_files_apply_to_templates_and_nested_skills() {
    let p = Project::new("ignores");
    let prompts = p.cwd.join(".pi/prompts");
    fs::write(prompts.join(".gitignore"), "*.md\n!keep.md\n").unwrap();
    fs::write(prompts.join("omit.md"), "omitted").unwrap();
    fs::write(prompts.join("keep.md"), "kept").unwrap();
    assert_eq!(
        p.request(&["--approve", "/omit"])["messages"][1]["content"][0]["text"],
        "/omit"
    );
    assert_eq!(
        p.request(&["--approve", "/keep"])["messages"][1]["content"][0]["text"],
        "kept"
    );
    let root = p.agent.join("skills");
    fs::create_dir_all(root.join("nested/skip")).unwrap();
    fs::write(root.join(".fdignore"), "**/skip/\n").unwrap();
    fs::write(
        root.join("nested/skip/SKILL.md"),
        "---\nname: omit\ndescription: skip this\n---\nbody",
    )
    .unwrap();
    assert_eq!(
        p.request(&["/skill:omit"])["messages"][1]["content"][0]["text"],
        "/skill:omit"
    );
}

#[test]
fn mcp_shell_preserves_command_arguments_and_reports_scope_and_option_errors() {
    let p = Project::new("mcp-shell-options");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .arg("mcp")
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("PI_CODING_AGENT_DIR", &p.agent)
            .current_dir(&p.cwd)
            .output()
            .unwrap()
    };
    let out = run(&[
        "add",
        "srv",
        "--url",
        "bad",
        "--url",
        "https://mcp.example",
        "--oauth-callback-port",
        "oops",
        "--oauth-callback-port",
        "8.123e3",
    ]);
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout)
            .contains("If it requires sign-in: typo mcp login srv")
    );
    let path = p.agent.join("mcp.json");
    let doc = json::parse(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(doc["mcpServers"]["srv"]["oauth"]["callbackPort"], 8123);
    for (args, expected) in [
        (
            vec![
                "add",
                "wrong",
                "--header",
                "malformed",
                "--env",
                "broken",
                "cmd",
            ],
            "--header only applies to HTTP servers",
        ),
        (vec!["list", "--weird"], "Unknown option --weird."),
        (vec!["logout", "--weird"], "Unknown option --weird."),
        (vec!["remove", "-l", "srv"], "omit --local"),
    ] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(expected),
            "{out:?}"
        );
    }
    let out = run(&[
        "add", "-l", "child", "runner", "--env", "x=y", "--local", "--", "pos",
    ]);
    assert!(out.status.success(), "{out:?}");
    let local = json::parse(&fs::read_to_string(p.cwd.join(".pi/mcp.json")).unwrap()).unwrap();
    assert_eq!(
        local["mcpServers"]["child"]["args"],
        json::array!["--env", "x=y", "--local", "--", "pos"]
    );
    assert!(String::from_utf8_lossy(&run(&["remove", "child"]).stderr).contains("use --local"));
    fs::write(&path, "{\n\t\"autoEnableCodemode\": false\n}\n").unwrap();
    assert!(run(&["add", "extra", "runner"]).status.success());
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("\n\t\t\"extra\": {")
    );
    fs::write(&path, "[1]").unwrap();
    let bad = run(&["add", "srv", "new-command"]);
    assert!(!bad.status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), "[1]");
    let list = run(&["list", "--json", "--"]);
    assert!(!list.status.success());
    assert!(list.stderr.is_empty(), "{list:?}");
    assert!(!json::parse(std::str::from_utf8(&list.stdout).unwrap()).unwrap()["errors"].is_empty());
}

#[test]
fn mcp_list_preserves_config_order_and_sessions_declare_both_concurrent_servers() {
    let p = Project::new("mcp-list-concurrent");
    let script = r#"import sys,time,json,pathlib
own,peer=map(pathlib.Path,sys.argv[1:3])
for line in sys.stdin:
    msg=json.loads(line)
    if msg.get("method")=="initialize":
        own.touch()
        deadline=time.monotonic()+4
        while not peer.exists():
            if time.monotonic()>deadline: sys.exit(2)
            time.sleep(.01)
        print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"result":{"serverInfo":{"name":"fixture","version":"1"},"protocolVersion":"2025-11-25","capabilities":{"tools":{}}}}),flush=True)
    elif msg.get("method")=="tools/list":
        print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"result":{"tools":[{"name":"hello","inputSchema":{"type":"object"}}]}}),flush=True)
"#;
    let a = p.dir.join("first").display().to_string();
    let b = p.dir.join("second").display().to_string();
    let cfg = json::object! {mcpServers:{zulu:{command:"python3",exposure:"direct",args:["-c",script,a.as_str(),b.as_str()]},paused:{enabled:false,command:"none"},alpha:{command:"python3",exposure:"direct",args:["-c",script,b.as_str(),a.as_str()]}}};
    fs::write(p.agent.join("mcp.json"), cfg.dump()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["mcp", "list", "--json"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    let report = json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
    assert!(out.status.success(), "{report}");
    let names = report["servers"]
        .members()
        .map(|s| s["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["zulu", "paused", "alpha"]);
    fs::remove_file(a).unwrap();
    fs::remove_file(b).unwrap();
    let req = p.request(&[
        "--provider",
        "openrouter",
        "--model",
        "openai/gpt-4o-mini",
        "--no-builtin-tools",
        "check",
    ]);
    let names = req["tools"]
        .members()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect::<Vec<_>>();
    let mut names = names;
    names.sort_unstable();
    assert_eq!(names, ["mcp__alpha__hello", "mcp__zulu__hello"]);
}
#[test]
fn mcp_shell_edits_selected_scope_without_starting_session() {
    let p = Project::new("mcp-shell");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .arg("mcp")
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("PI_CODING_AGENT_DIR", &p.agent)
            .current_dir(&p.cwd)
            .output()
            .unwrap()
    };
    let global = p.agent.join("mcp.json");
    let local = p.cwd.join(".pi/mcp.json");
    fs::write(
        &global,
        r#"{"autoEnableCodemode":false,"mcpServers":{"keep":{"enabled":false}}}"#,
    )
    .unwrap();
    for args in [
        vec![
            "add",
            "tools",
            "--env",
            "X=a=b",
            "--exposure",
            "codemode-deferred",
            "--",
            "runner",
            "--local",
        ],
        vec![
            "add",
            "tools",
            "-l",
            "--url",
            "https://example.com/mcp",
            "--bearer-token-env-var",
            "TOKEN",
            "--oauth-callback-port",
            "8123",
        ],
    ] {
        let out = run(&args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let read = |path: &std::path::Path| json::parse(&fs::read_to_string(path).unwrap()).unwrap();
    let doc = read(&global);
    assert_eq!(
        doc["mcpServers"]["tools"],
        json::object! {command:"runner",args:["--local"],env:{X:"a=b"},exposure:"codemode"}
    );
    let http = &read(&local)["mcpServers"]["tools"];
    assert_eq!(http["headers"]["Authorization"], "Bearer ${TOKEN}");
    assert_eq!(http["oauth"]["callbackPort"], 8123);
    assert!(
        run(&[
            "add",
            "tools",
            "--env",
            "X=x",
            "--url",
            "https://example.com"
        ])
        .status
        .code()
            == Some(1)
    );
    assert_eq!(read(&global), doc);
    assert!(run(&["add", "tools", "replacement"]).status.success());
    assert_eq!(
        read(&global)["mcpServers"]["tools"],
        json::object! {command:"replacement"}
    );
    assert!(run(&["remove", "tools"]).status.success());
    assert_eq!(
        read(&global),
        json::object! {autoEnableCodemode:false,mcpServers:{keep:{enabled:false}}}
    );
    assert_eq!(run(&["remove", "tools"]).status.code(), Some(1));
    assert!(read(&local)["mcpServers"].has_key("tools"));
    fs::write(&global, "{broken").unwrap();
    assert_eq!(run(&["add", "new", "cmd"]).status.code(), Some(1));
    assert_eq!(fs::read_to_string(global).unwrap(), "{broken");
}

#[test]
fn mcp_list_discovers_stdio_tools_and_respects_project_trust() {
    let p = Project::new("mcp-list");
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    let global = json::object! {mcpServers:{fixture:{command:"python3",args:[peer],env:{MCP_FIXTURE_NAME:"read"},timeout:5,toolExposure:{"*":"deferred",edit:"hidden"}},unused:{command:"missing-command",enabled:false}}};
    fs::write(p.agent.join("mcp.json"), global.dump()).unwrap();
    fs::write(p.cwd.join(".pi/mcp.json"),r#"{"mcpServers":{"fixture":{"command":"missing-command","enabled":false},"bad":{"type":"sse","url":"https://example.invalid"}}}"#).unwrap();
    let list = || {
        let out = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["mcp", "list", "--json"])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("PI_CODING_AGENT_DIR", &p.agent)
            .current_dir(&p.cwd)
            .output()
            .unwrap();
        (
            out.status.code(),
            json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap(),
        )
    };
    let (code, doc) = list();
    assert_eq!(code, Some(0), "{doc}");
    assert!(doc.has_key("note"));
    let peer = &doc["servers"][0];
    assert_eq!(peer["state"], "connected");
    assert_eq!(peer["tools"], json::array!["read", "edit"]);
    assert_eq!(
        peer["toolExposure"],
        json::object! {read:"deferred",edit:"hidden"}
    );
    assert_eq!(peer["resources"], 1);
    assert_eq!(peer["resourceTemplates"], 0);
    assert_eq!(doc["servers"][1]["state"], "disabled");
    let mut trust = json::JsonValue::new_object();
    trust[p.cwd.canonicalize().unwrap().to_str().unwrap()] = true.into();
    fs::write(p.agent.join("trust.json"), trust.dump()).unwrap();
    let (code, doc) = list();
    assert_eq!(code, Some(1));
    assert_eq!(doc["servers"][0]["scope"], "project");
    assert_eq!(doc["servers"][0]["state"], "disabled");
    assert!(doc["errors"][0].as_str().unwrap().contains("legacy SSE"));
}

#[test]
fn mcp_list_reports_timed_out_and_missing_servers() {
    let p = Project::new("mcp-timeout");
    fs::write(p.agent.join("mcp.json"),r#"{"mcpServers":{"silent":{"command":"sleep","args":["15"],"timeout":0.1},"missing":{"command":"/missing/mcp/fixture"},"noisy":{"command":"python3","args":["-c","import sys; print('start' + 'X'*70000 + ' last diagnostic', file=sys.stderr)"]}}}"#).unwrap();
    let start = std::time::Instant::now();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["mcp", "list", "--json"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    let doc = json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        doc["servers"][0]["error"],
        "MCP request timed out after 100ms"
    );
    assert_eq!(doc["servers"][1]["state"], "failed");
    let diagnostic = doc["servers"][2]["error"].as_str().unwrap();
    let (_, tail) = diagnostic.split_once('\n').unwrap();
    assert_eq!(tail.len(), 2000);
    assert!(tail.ends_with(" last diagnostic"));
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn mcp_validates_handshake_and_paginated_tool_responses() {
    let p = Project::new("mcp-invalid-initialize");
    let script = p.dir.join("peer.py");
    fs::write(&script, r#"import json, sys
fixture = json.loads(sys.argv[1])
for line in sys.stdin:
    request = json.loads(line)
    if "id" not in request: continue
    result = fixture
    if request["method"] == "initialize" and "tools" in fixture:
        result = {"protocolVersion":"2025-11-25", "capabilities":{"tools":{}}, "serverInfo":{"name":"fixture","version":"1"}}
    if request["method"] == "tools/list" and fixture.get("nextCursor") == "endless":
        result = {"tools":[], "nextCursor":str(request["id"])}
    print(json.dumps({"jsonrpc":"2.0", "id":request["id"], "result":result}), flush=True)
"#).unwrap();
    let valid = json::object! {protocolVersion:"2025-11-25", capabilities:{}, serverInfo:{name:"fixture",version:"1"}};
    let mut cases = Vec::new();
    let mut missing = valid.clone();
    missing.remove("serverInfo");
    cases.push((missing, "Invalid MCP initialize result"));
    let mut invalid = valid.clone();
    invalid["instructions"] = false.into();
    cases.push((invalid, "Invalid MCP initialize result"));
    let mut newer = valid;
    newer["protocolVersion"] = "future".into();
    cases.push((
        newer,
        "MCP server selected unsupported protocol version future",
    ));
    cases.extend([
        (
            json::object! {tools:[{name:"missing schema"}]},
            "Invalid entry in MCP tools/list result: \"missing schema\" has no inputSchema object",
        ),
        (
            json::object! {tools:[],nextCursor:12},
            "Invalid MCP tools/list cursor",
        ),
        (
            json::object! {tools:[],nextCursor:"same"},
            "MCP tools/list returned duplicate cursor: same",
        ),
        (
            json::object! {tools:[],nextCursor:"endless"},
            "MCP tools/list exceeded 1000 pages",
        ),
    ]);
    let mut servers = json::JsonValue::new_object();
    for (i, (reply, _)) in cases.iter().enumerate() {
        servers[i.to_string().as_str()] =
            json::object! {command:"python3",args:[script.to_str().unwrap(),reply.dump()]};
    }
    fs::write(
        p.agent.join("mcp.json"),
        json::object! {mcpServers:servers}.dump(),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["mcp", "list", "--json"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let doc = json::parse(std::str::from_utf8(&output.stdout).unwrap()).unwrap();
    assert_eq!(doc["servers"].len(), cases.len());
    for (server, (_, expected)) in doc["servers"].members().zip(cases) {
        assert_eq!(server["error"], expected);
    }
}

#[test]
fn mcp_times_out_tool_listing_and_notifies_the_peer() {
    let p = Project::new("mcp-list-cancel");
    let script = p.dir.join("peer.py");
    let marker = p.dir.join("cancel.json");
    fs::write(&script, r#"import json, sys
from pathlib import Path
for line in sys.stdin:
    message = json.loads(line)
    method = message["method"]
    if method == "initialize":
        assert "_meta" not in message["params"]
        print(json.dumps({"jsonrpc":"2.0", "id":message["id"], "result":{"serverInfo":{"name":"fixture","version":"1"}, "protocolVersion":"2025-11-25", "capabilities":{"tools":{}}}}), flush=True)
    elif method == "tools/list":
        listing = message["id"]
    elif method == "notifications/cancelled":
        assert message["params"]["requestId"] == listing
        Path(sys.argv[1]).write_text(json.dumps(message["params"]))
"#).unwrap();
    let config = json::object! {mcpServers:{peer:{command:"python3",args:[script.to_str().unwrap(),marker.to_str().unwrap()],timeout:0.5}}};
    fs::write(p.agent.join("mcp.json"), config.dump()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["mcp", "list", "--json"])
        .current_dir(&p.cwd)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let list = json::parse(std::str::from_utf8(&output.stdout).unwrap()).unwrap();
    assert_eq!(
        list["servers"][0]["error"],
        "MCP request timed out after 500ms"
    );
    let cancel = json::parse(&fs::read_to_string(marker).unwrap()).unwrap();
    assert_eq!(cancel["reason"], "Request timed out");
}

#[test]
fn direct_mcp_tool_round_trip_uses_discovered_schema_and_keeps_session() {
    let p = Project::new("mcp-direct");
    fs::File::create(p.agent.join("mcp.log"))
        .unwrap()
        .set_len(5 * 1024 * 1024 + 1)
        .unwrap();
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    let config = json::object! {mcpServers:{"my-peer":{command:"python3",args:[peer],cwd:p.agent.to_str().unwrap(),env:{MCP_FIXTURE_NAME:"echo.count",MCP_VALIDATE_ARGS:"1",MCP_EXPECT_ROOT:p.cwd.to_str().unwrap(),MCP_CLOSE_MARKER:p.dir.join("closed").to_str().unwrap()},timeout:5,toolExposure:{"echo.*":"direct",edit:"hidden"}}}};
    fs::write(p.agent.join("mcp.json"), config.dump()).unwrap();
    fs::write(p.dir.join("curl"),r#"#!/bin/sh
set -eu
if [ -e first-request ]; then
  cat > request
  printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
  cat > first-request
  printf 'data: %s\n\n' '{"choices":[{"delta":{"content":null,"tool_calls":[{"id":"invalid","type":"function","function":{"name":"mcp__my_peer__echo_count","arguments":"{\"count\":\"0\",\"flags\":{\"ok\":\"true\"}}"},"index":0},{"id":"call-1","type":"function","function":{"name":"mcp__my_peer__echo_count","arguments":"{\"count\":\"7\",\"flags\":{\"ok\":\"true\"}}"},"index":1}]},"finish_reason":"tool_calls"}]}'
fi
"#).unwrap();
    let output = p.run(&["--mode", "json", "--no-builtin-tools", "count"]);
    let updates: Vec<_> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .filter(|e| e["type"] == "tool_execution_update")
        .collect();
    assert_eq!(updates.len(), 2);
    for (event, expected) in updates.iter().zip(["Progress 1/3", "Finishing"]) {
        assert_eq!(event["toolCallId"], "call-1");
        assert_eq!(event["toolName"], "mcp__my_peer__echo_count");
        let partial = &event["partialResult"];
        assert_eq!(partial["content"][0]["text"], expected);
        assert_eq!(
            partial["details"],
            json::object! {server:"my-peer",tool:"echo.count"}
        );
    }
    let req = p.request_payload();
    assert_eq!(
        fs::metadata(p.agent.join("mcp.log.1")).unwrap().len(),
        5 * 1024 * 1024 + 1
    );
    let log = fs::read_to_string(p.agent.join("mcp.log")).unwrap();
    assert!(
        log.ends_with("Z [my-peer] debug fixture: counting\n    items\n"),
        "{log}"
    );
    assert_eq!(fs::read_to_string(p.dir.join("closed")).unwrap(), "closed");
    assert_eq!(req["tools"].len(), 2, "{req}");
    assert!(
        req["tools"]
            .members()
            .any(|t| t["function"]["name"] == "codemode")
    );
    let tool = &req["tools"]
        .members()
        .find(|t| t["function"]["name"] == "mcp__my_peer__echo_count")
        .unwrap()["function"];
    assert_eq!(tool["name"], "mcp__my_peer__echo_count");
    assert_eq!(tool["description"], "Echo the count");
    assert_eq!(tool["parameters"]["properties"]["count"]["type"], "integer");
    let rejected = req["messages"]
        .members()
        .find(|m| m["tool_call_id"] == "invalid")
        .unwrap();
    assert!(
        rejected["content"]
            .as_str()
            .unwrap()
            .contains("count: must be >= 1")
    );
    let reply = req["messages"].members().last().unwrap();
    assert_eq!(reply["role"], "tool");
    assert_eq!(reply["content"], "count=7");
    assert_eq!(reply["tool_call_id"], "call-1");
}

fn declarations(req: &json::JsonValue) -> Vec<String> {
    req["tools"]
        .members()
        .map(|tool| {
            let function = &tool["function"];
            format!(
                "{}: {}",
                function["name"].as_str().unwrap(),
                function["description"].as_str().unwrap()
            )
        })
        .collect()
}

/// A `tools/list_changed` notification never means "the client already refreshed".
/// The replacement catalog is published at the first model request that starts
/// after the refresh finished, so both orderings are pinned with a server side
/// barrier instead of a sleep:
///
/// * `before-result`: the notifying call keeps its reply back until the refresh
///   result was accepted (proved by the client starting a second refresh).
/// * `after-request`: the notification is published by a call returned by the
///   following request, so that request provably still carries the old catalog.
#[test]
fn streamable_http_mcp_tool_round_trip_and_session_close() {
    for (ordering, expected) in [
        (
            "before-result",
            vec!["Find a document", "Find a revised document"],
        ),
        (
            "after-request",
            vec![
                "Find a document",
                "Find a document",
                "Find a revised document",
            ],
        ),
    ] {
        for listener in [false, true] {
            let label = format!(
                "mcp-http-{ordering}-{}",
                if listener { "listener" } else { "post" }
            );
            let p = Project::new(&label);
            if listener {
                fs::write(p.cwd.join("enable-listener"), "").unwrap();
            }
            fs::write(p.cwd.join("ordering"), ordering).unwrap();
            fs::write(
                p.dir.join("curl"),
                include_str!("fixtures/mcp_http_curl.py"),
            )
            .unwrap();
            fs::write(p.agent.join("mcp.json"),r#"{"mcpServers":{"docs":{"url":"https://mcp.invalid/rpc","exposure":"direct","headers":{"Authorization":"Bearer ${OPENROUTER_API_KEY}"}}}}"#).unwrap();
            let req = p.request(&["--no-builtin-tools", "find a document"]);
            assert_eq!(
                req["messages"].members().last().unwrap()["content"],
                "HTTP tool replied",
                "{label}"
            );
            for (index, description) in expected.iter().enumerate() {
                let request = p.payload(&format!("provider-request-{}", index + 1));
                assert_eq!(
                    declarations(&request),
                    [format!("mcp__docs__lookup: {description}")],
                    "{label}: request {}",
                    index + 1
                );
            }
            let extra = p
                .cwd
                .join(format!("provider-request-{}", expected.len() + 1));
            assert!(!extra.exists(), "{label}: extra model request");
            let log = fs::read_to_string(p.cwd.join("http-log")).unwrap();
            assert_eq!(log.lines().last(), Some("DELETE"), "{label}: {log}");
            let count = |method| log.lines().filter(|line| *line == method).count();
            assert_eq!(count("GET"), if listener { 3 } else { 1 }, "{label}: {log}");
            assert_eq!(count("tools/list"), 3, "{label}: {log}");
            assert_eq!(
                count("response"),
                if listener { 3 } else { 2 },
                "{label}: {log}"
            );
            assert!(p.cwd.join("refresh-consumed").exists(), "{label}");
            if listener {
                assert!(p.cwd.join("standalone-pong").exists(), "{label}");
                assert!(p.cwd.join("list-resumed").exists(), "{label}");
                assert!(p.cwd.join("listener-closed").exists(), "{label}");
            }
        }
    }
}

#[test]
fn deferred_search_loads_tools_for_the_current_session() {
    check_deferred_search("mcp-search", false);
}

#[test]
fn deferred_tool_declarations_stay_at_their_discovery_point_on_supported_models() {
    check_deferred_search("mcp-search-anchored", true);
}

fn check_deferred_search(label: &str, anchored: bool) {
    let p = Project::new(label);
    if !anchored {
        p.enable_node();
        let extensions = p.agent.join("extensions");
        fs::create_dir(&extensions).unwrap();
        fs::write(
            extensions.join("observe.js"),
            r#"
            import {appendFileSync} from "node:fs";
            export default pi => {
                for (const name of ["session_start", "before_provider_request"]) {
                    pi.on(name, () => {
                        pi.getActiveTools().pop();
                        appendFileSync("tool-views", JSON.stringify(pi.getActiveTools()) + "\n");
                    });
                }
            };
        "#,
        )
        .unwrap();
    }
    if anchored {
        fs::write(p.agent.join("models.json"),r#"{"providers":{"openrouter":{"models":[{"id":"fixture/anchored","compat":{"supportsMidConvoSystemMessages":true,"supportsMidConvoToolAdditions":true}}]}}}"#).unwrap();
    }

    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/tool_search_provider.py"),
    )
    .unwrap();
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    let cfg = json::object! {mcpServers:{peer:{command:"python3",args:[peer],env:{MCP_FIXTURE_NAME:"echo_count"},exposure:"deferred",toolExposure:{edit:"hidden"}}}};
    fs::write(p.agent.join("mcp.json"), cfg.dump()).unwrap();
    let path = p.dir.join("session.jsonl");
    for (prompt, expected) in [("find a tool", "success"), ("resume check", "restored")] {
        let out = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args([
                "-p",
                "--no-builtin-tools",
                "--session",
                path.to_str().unwrap(),
                prompt,
            ])
            .args(if anchored {
                vec!["--provider", "openrouter", "--model", "fixture/anchored"]
            } else {
                vec![]
            })
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &p.dir)
            .env("PI_CODING_AGENT_DIR", &p.agent)
            .env("OPENROUTER_API_KEY", "fixture")
            .env("PATH", format!("{}:/usr/bin:/bin", p.dir.display()))
            .current_dir(&p.cwd)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(std::str::from_utf8(&out.stdout).unwrap().trim(), expected);
    }
    if !anchored {
        let contents = fs::read_to_string(p.cwd.join("tool-views")).unwrap();
        let views: Vec<_> = contents
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect();
        let initial = json::array!["tool_search"];
        let discovered = json::array!["tool_search", "mcp__peer__echo_count"];
        assert_eq!(
            views,
            [
                initial.clone(),
                initial.clone(),
                discovered.clone(),
                discovered,
                initial.clone(),
                initial
            ]
        );
    }
}

#[test]
fn mcp_notification_replaces_declarations_and_revokes_queued_calls() {
    let p = Project::new("mcp-dynamic");
    p.enable_node();
    fs::create_dir(p.agent.join("extensions")).unwrap();
    fs::write(
        p.agent.join("extensions/catalog.js"),
        r#"
        import {appendFileSync} from "node:fs";
        export default pi => pi.on("before_provider_request", () => {
            appendFileSync("active-names", JSON.stringify(pi.getActiveTools()) + "\n");
            const visible = pi.getAllTools().find(t => t.name === "mcp__peer__new");
            if (visible) appendFileSync("mcp-info",JSON.stringify(visible)+"\n");
            appendFileSync("registered-mcp", JSON.stringify(Object.fromEntries(pi.getAllTools().filter(t=>t.namespace?.name === "mcp__peer").map(t=>[t.name,t.exposure]))) + "\n");
        });
    "#,
    )
    .unwrap();
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/mcp_dynamic_provider.py"),
    )
    .unwrap();
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    let cfg = json::object! {mcpServers:{peer:{command:"python3",args:[peer],env:{MCP_FIXTURE_NAME:"old",MCP_REPLACE_WITH:"new"},exposure:"direct",toolExposure:{edit:"hidden"}}}};
    fs::write(p.agent.join("mcp.json"), cfg.dump()).unwrap();
    let req = p.request(&["--no-builtin-tools", "exercise catalog change"]);
    let snapshots = fs::read_to_string(p.cwd.join("active-names")).unwrap();
    assert_eq!(
        snapshots.lines().collect::<Vec<_>>(),
        [
            r#"["mcp__peer__old"]"#,
            r#"["mcp__peer__new"]"#,
            r#"["mcp__peer__new"]"#
        ]
    );
    let registry = fs::read_to_string(p.cwd.join("registered-mcp")).unwrap();
    let mut snapshots = registry.lines().map(|s| json::parse(s).unwrap());
    let before = snapshots.next().unwrap();
    assert_eq!(before["mcp__peer__old"], "direct");
    assert_eq!(before["mcp__peer__edit"], "hidden");
    let after = snapshots.next().unwrap();
    assert_eq!(after["mcp__peer__old"], "hidden");
    assert_eq!(after["mcp__peer__new"], "direct");
    let metadata = fs::read_to_string(p.cwd.join("mcp-info")).unwrap();
    let metadata = json::parse(metadata.lines().next().unwrap()).unwrap();
    assert_eq!(
        metadata["annotations"],
        json::object! {readOnlyHint:true,destructiveHint:false}
    );
    assert_eq!(metadata["sourceInfo"]["path"], "builtin:mcp");
    assert_eq!(metadata["namespace"]["name"], "mcp__peer");
    assert_eq!(req["tools"].len(), 1);
    assert_eq!(req["tools"][0]["function"]["name"], "mcp__peer__new");
    assert_eq!(
        req["messages"].members().last().unwrap()["content"],
        "count=3"
    );
}

#[test]
fn stdio_mcp_reconnects_after_a_crash_and_publishes_the_new_catalog() {
    let p = Project::new("mcp-restart");
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/mcp_restart_provider.py"),
    )
    .unwrap();
    let peer = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/mcp_stdio_lifecycle.py"
    );
    let cfg = json::object! {mcpServers:{peer:{command:"python3",args:[peer],env:{MCP_LIFECYCLE_MODE:"crash-restart",MCP_LIFECYCLE_DIR:p.dir.to_str().unwrap()},exposure:"direct"}}};
    fs::write(p.agent.join("mcp.json"), cfg.dump()).unwrap();
    let req = p.request(&["--no-builtin-tools", "restart after crash"]);
    assert_eq!(req["tools"].len(), 1);
    assert_eq!(req["tools"][0]["function"]["name"], "mcp__peer__revived");
    assert_eq!(
        req["messages"].members().last().unwrap()["content"],
        "ok:after-crash"
    );
    assert_eq!(
        fs::read_to_string(p.dir.join("peer-starts"))
            .unwrap()
            .lines()
            .count(),
        2
    );
}

#[test]
fn idle_mcp_server_can_publish_its_first_tool_during_a_model_request() {
    let p = Project::new("mcp-idle");
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/mcp_dynamic_provider.py"),
    )
    .unwrap();
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    let cfg = json::object! {mcpServers:{peer:{command:"python3",args:[peer],env:{MCP_FIXTURE_NAME:"empty",MCP_START_EMPTY:"1"},exposure:"direct",toolExposure:{edit:"hidden"}}}};
    fs::write(p.agent.join("mcp.json"), cfg.dump()).unwrap();
    fs::write(
        p.agent.join("settings.json"),
        r#"{"defaultTools":["read"]}"#,
    )
    .unwrap();
    let req = p.request(&["publish from idle"]);
    assert_eq!(req["tools"].len(), 2);
    assert_eq!(
        req["messages"].members().last().unwrap()["content"],
        "count=4"
    );
}

#[test]
fn mcp_resource_discovery_pagination_partial_failures_and_read() {
    let p = Project::new("resource-access");
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/mcp_resource_provider.py"),
    )
    .unwrap();
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    let server = json::object! {command:"python3",args:[peer],env:{MCP_FIXTURE_NAME:"echo",MCP_TWO_PAGES:"yes"},exposure:"direct",toolExposure:{"*":"hidden"}};
    let mut unavailable = server.clone();
    unavailable["env"]["MCP_FAIL_LIST"] = "yes".into();
    unavailable["env"]["MCP_TEMPLATES"] = "yes".into();
    let cfg = json::object! {mcpServers:{unavailable:unavailable,peer:server}};
    fs::write(p.agent.join("mcp.json"), cfg.dump()).unwrap();
    let req = p.request(&["--no-builtin-tools", "read a resource"]);
    assert_eq!(
        req["messages"].members().last().unwrap()["content"],
        "the resource body"
    );
}

#[test]
fn explicitly_selected_mcp_resource_respects_server_exposure() {
    let p = Project::new("resource-selection");
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    let mut cfg = json::object! {mcpServers:{peer:{command:"python3",args:[peer],env:{MCP_FIXTURE_NAME:"echo"}}}};
    let config = p.agent.join("mcp.json");
    let args = ["--tools", "read_mcp_resource", "check tool declaration"];
    fs::write(&config, cfg.dump()).unwrap();
    assert!(p.request(&args)["tools"].is_empty());

    cfg["mcpServers"]["peer"]["exposure"] = "direct".into();
    fs::write(config, cfg.dump()).unwrap();
    let req = p.request(&args);
    assert_eq!(req["tools"].len(), 1);
    assert_eq!(req["tools"][0]["function"]["name"], "read_mcp_resource");
}

#[test]
fn mcp_provider_auth_refreshes_the_api_key_between_requests() {
    let p = Project::new("mcp-provider-auth");
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/mcp_provider_auth.py"),
    )
    .unwrap();
    p.enable_node();
    let ext = p.cwd.join("auth-provider.mjs");
    fs::write(&ext, r#"export default pi => pi.registerProvider("docs-login", {apiKey:"ignored-extension-key"});"#).unwrap();
    fs::write(
        p.agent.join("auth.json"),
        r#"{"docs-login":{"type":"api_key","key":"fixture-original"}}"#,
    )
    .unwrap();
    fs::write(p.agent.join("mcp.json"),r#"{"mcpServers":{"docs":{"url":"https://mcp.invalid/rpc","auth":{"provider":"docs-login"},"exposure":"direct"}}}"#).unwrap();
    let req = p.request(&[
        "-e",
        ext.to_str().unwrap(),
        "--no-builtin-tools",
        "check credential",
    ]);
    assert_eq!(
        req["tools"][0]["function"]["name"],
        "mcp__docs__from_provider"
    );
}

#[test]
fn mcp_list_distinguishes_sign_in_challenges_and_invalid_provider_auth() {
    let p = Project::new("mcp-auth-status");
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/mcp_provider_auth.py"),
    )
    .unwrap();
    fs::write(p.agent.join("mcp.json"),r#"{"mcpServers":{"challenge":{"url":"https://mcp.invalid/challenge"},"fixed":{"url":"https://mcp.invalid/challenge","headers":{"Authorization":"Bearer fixture"}},"invalid":{"url":"http://localhost.example/challenge","auth":{"provider":"openrouter"},"enabled":false}}}"#).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["mcp", "list", "--json"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .env("PATH", format!("{}:/usr/bin:/bin", p.dir.display()))
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let doc = json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
    assert_eq!(doc["servers"][0]["state"], "needs-auth");
    assert!(!doc["servers"][0].has_key("error"));
    assert_eq!(doc["servers"][1]["state"], "failed");
    assert!(
        doc["errors"][0]
            .as_str()
            .unwrap()
            .contains("auth requires an https URL")
    );
}

#[test]
fn mcp_oauth_legacy_state_is_claimed_once_and_logout_is_scoped() {
    let p = Project::new("mcp-oauth-store");
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/mcp_provider_auth.py"),
    )
    .unwrap();
    let url = "https://mcp.invalid/oauth";
    let cfg = json::object! {mcpServers:{"first-account":{url:url},second:{url:url,enabled:false}}};
    fs::write(p.agent.join("mcp.json"), cfg.dump()).unwrap();
    let mut states = json::JsonValue::new_object();
    states[url] = json::object! {tokens:{access_token:"expired-fixture"}};
    let other = "mcp__second|https://mcp.invalid/oauth";
    states[other] = json::object! {tokens:{access_token:"another-fixture"}};
    states["mcp__first_account|https://mcp.invalid/oauth"] = json::JsonValue::Null;
    let path = p.agent.join("mcp-auth.json");
    fs::write(&path, states.dump()).unwrap();
    let invoke = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .arg("mcp")
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("PI_CODING_AGENT_DIR", &p.agent)
            .env("PATH", format!("{}:/usr/bin:/bin", p.dir.display()))
            .current_dir(&p.cwd)
            .output()
            .unwrap()
    };
    let run = |args: &[&str]| {
        let out = invoke(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(
        json::parse(&run(&["list", "--json"])).unwrap()["servers"][0]["state"],
        "connected"
    );
    // Repeat initialization with credentials changing during each challenge.
    for (header, expected) in [
        ("Basic error=insufficient_scope", "connected"),
        ("Bearer error=INSUFFICIENT_SCOPE", "connected"),
        ("Bearer error=insufficient_scope_extra", "connected"),
        ("DPoP error=\"insufficient_scope\"", "needs-auth"),
    ] {
        fs::write(&path, states.dump()).unwrap();
        fs::write(
            p.cwd.join("challenge-response"),
            format!("HTTP/1.1 403 Forbidden\r\nWWW-Authenticate: {header}\r\n\r"),
        )
        .unwrap();
        let out = invoke(&["list", "--json"]);
        let report = json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
        assert_eq!(report["servers"][0]["state"], expected, "{header}");
    }
    let migrated = json::parse(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        migrated["mcp__first_account|https://mcp.invalid/oauth"],
        json::object! {tokens:{access_token:"stored-oauth-fixture"}}
    );
    assert!(!migrated.has_key(url));
    fs::remove_file(p.cwd.join("challenge-response")).unwrap();
    for expired in [false, true] {
        let initial = p.cwd.join("initial-request");
        fs::remove_file(&initial).unwrap();
        let account = "mcp__first_account|https://mcp.invalid/oauth";
        let mut saved = migrated.clone();
        saved[account] = json::object! {
            serverUrl:url, clientInformation:{client_id:"docs client"},
            discovery:{authorizationServerUrl:"https://issuer.invalid", authorizationServerMetadata:{token_endpoint:"https://issuer.invalid/token"},resourceMetadata:{resource:"https://mcp.invalid/"}},
            tokens:{access_token:"expired-fixture",refresh_token:"refresh fixture",scope:"read"}
        };
        if expired {
            saved[account]["tokensExpireAt"] = 1.into();
        }
        fs::write(&path, saved.dump()).unwrap();
        let report = json::parse(&run(&["list", "--json"])).unwrap();
        assert_eq!(report["servers"][0]["state"], "connected");
        assert_eq!(initial.exists(), !expired);
        let saved = json::parse(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved[account]["tokens"]["refresh_token"], "rotated-fixture");
        assert_eq!(saved[account]["tokens"]["scope"], "read");
        assert!(saved[account]["tokensExpireAt"].as_f64().unwrap() > 1.);
    }
    assert!(run(&["logout", "first-account"]).contains("Signed out"));
    // A no-op logout must leave formatting and file identity alone.
    let untouched = fs::read_to_string(&path).unwrap().replace("  ", "\t");
    fs::write(&path, &untouched).unwrap();
    assert!(run(&["logout", "first-account"]).contains("No stored credentials"));
    assert_eq!(fs::read_to_string(&path).unwrap(), untouched);
    let remaining = json::parse(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[other], states[other]);
    for empty in ["", "  \n", "null", "[]", "23"] {
        fs::write(&path, empty).unwrap();
        assert!(run(&["logout", "first-account"]).contains("No stored credentials"));
        assert_eq!(fs::read_to_string(&path).unwrap(), empty);
    }
    fs::write(&path, "{broken").unwrap();
    let bad = invoke(&["logout", "first-account"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("mcp-auth.json"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "{broken");
}

#[test]
fn mcp_oauth_discards_only_credentials_rejected_by_the_issuer() {
    let p = Project::new("mcp-oauth-invalid-grant");
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/mcp_provider_auth.py"),
    )
    .unwrap();
    let url = "https://mcp.invalid/oauth";
    fs::write(
        p.agent.join("mcp.json"),
        json::object! {mcpServers:{"first-account":{url:url}}}.dump(),
    )
    .unwrap();
    let account = "mcp__first_account|https://mcp.invalid/oauth";
    let state = json::object! {
        serverUrl:url, clientInformation:{client_id:"docs client"}, tokensExpireAt:9000000000000u64,
        discovery:{authorizationServerUrl:"https://issuer.invalid", authorizationServerMetadata:{token_endpoint:"https://issuer.invalid/token"},resourceMetadata:{resource:"https://mcp.invalid/"}},
        tokens:{access_token:"expired-fixture",refresh_token:"refresh fixture",scope:"read"}
    };
    let path = p.agent.join("mcp-auth.json");
    for (code, status) in [
        ("invalid_grant", 400),
        ("invalid_client", 200),
        ("unauthorized_client", 401),
        ("temporarily_unavailable", 503),
    ] {
        let mut states = json::object! {other:{tokens:{access_token:"other fixture"}}};
        states[account] = state.clone();
        fs::write(&path, states.dump()).unwrap();
        fs::write(
            p.cwd.join("token-error"),
            format!("{}\n{status}", json::object! {error:code}.dump()),
        )
        .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["mcp", "list", "--json"])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("PI_CODING_AGENT_DIR", &p.agent)
            .env("PATH", format!("{}:/usr/bin:/bin", p.dir.display()))
            .current_dir(&p.cwd)
            .output()
            .unwrap();
        let report = json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
        let saved = json::parse(&fs::read_to_string(&path).unwrap()).unwrap();
        let mut expected = state.clone();
        if code == "temporarily_unavailable" {
            assert_eq!(report["servers"][0]["state"], "failed");
        } else {
            assert_eq!(report["servers"][0]["state"], "needs-auth", "{report}");
            expected.remove("tokens");
            expected.remove("tokensExpireAt");
            if code != "invalid_grant" {
                expected.remove("clientInformation");
                expected.remove("discovery");
            }
        }
        assert_eq!(saved[account], expected, "{code}");
        assert_eq!(saved["other"], states["other"]);
    }
}

#[test]
fn mcp_oauth_discovers_and_validates_the_token_issuer() {
    let p = Project::new("mcp-oauth-discovery");
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/mcp_provider_auth.py"),
    )
    .unwrap();
    let server = "https://mcp.invalid/oauth";
    let key = "mcp__first_account|https://mcp.invalid/oauth";
    let resource = "https://mcp.invalid/.well-known/oauth-protected-resource";
    let hint = "https://mcp.invalid/custom-resource";
    let configured = "https://issuer.invalid/configured";
    let oauth = "https://issuer.invalid/.well-known/oauth-authorization-server/tenant";
    let oidc = "https://issuer.invalid/.well-known/openid-configuration/tenant";
    let tenant = "https://issuer.invalid/tenant/.well-known/openid-configuration";
    for (mode, requests) in [
        (
            "default",
            vec![
                format!("{resource}/oauth"),
                resource.into(),
                oauth.into(),
                oidc.into(),
                tenant.into(),
            ],
        ),
        (
            "challenge",
            vec![hint.into(), oauth.into(), oidc.into(), tenant.into()],
        ),
        (
            "configured",
            vec![
                format!("{resource}/oauth"),
                resource.into(),
                configured.into(),
                tenant.into(),
            ],
        ),
        (
            "mismatch",
            vec![hint.into(), oauth.into(), oidc.into(), tenant.into()],
        ),
    ] {
        let mut cfg = json::object! {mcpServers:{"first-account":{url:server}}};
        let mut state = json::object! {serverUrl:server,clientInformation:{client_id:"docs client"},
        tokens:{access_token:"expired-fixture",refresh_token:"refresh fixture"}};
        if mode == "configured" {
            cfg["mcpServers"]["first-account"]["oauth"] =
                json::object! {authServerMetadataUrl:configured};
            state["discovery"] = json::object! {authorizationServerUrl:"https://ignored.invalid"};
        }
        let challenge = if matches!(mode, "challenge" | "mismatch") {
            format!("WWW-Authenticate: Bearer resource_metadata=\"{hint}\"\r\n")
        } else {
            String::new()
        };
        if mode == "mismatch" {
            fs::write(p.cwd.join("issuer-mismatch"), "").unwrap();
        }
        fs::write(
            p.cwd.join("challenge-response"),
            format!("HTTP/1.1 401 Unauthorized\r\n{challenge}\r"),
        )
        .unwrap();
        fs::write(p.cwd.join("metadata-requests"), "").unwrap();
        let mut states = json::JsonValue::new_object();
        states[key] = state.clone();
        let path = p.agent.join("mcp-auth.json");
        fs::write(&path, states.dump()).unwrap();
        fs::write(p.agent.join("mcp.json"), cfg.dump()).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["mcp", "list", "--json"])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("PI_CODING_AGENT_DIR", &p.agent)
            .env("PATH", format!("{}:/usr/bin:/bin", p.dir.display()))
            .current_dir(&p.cwd)
            .output()
            .unwrap();
        let report = json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
        let log = fs::read_to_string(p.cwd.join("metadata-requests")).unwrap();
        assert_eq!(
            log.lines().collect::<Vec<_>>(),
            requests,
            "{mode}: {report}"
        );
        let saved = json::parse(&fs::read_to_string(path).unwrap()).unwrap();
        if mode == "mismatch" {
            assert_eq!(saved[key], state);
            assert!(report.dump().contains("issuer mismatch"), "{report}");
        } else {
            assert_eq!(report["servers"][0]["state"], "connected", "{report}");
            assert_eq!(saved[key]["tokens"]["refresh_token"], "rotated-fixture");
            if mode == "configured" {
                assert_eq!(saved[key]["discovery"], state["discovery"]);
            } else {
                assert_eq!(
                    saved[key]["discovery"]["authorizationServerUrl"],
                    "https://issuer.invalid/tenant"
                );
            }
        }
    }
}

#[test]
fn codemode_runs_deferred_mcp_calls_and_commits_only_successful_store_writes() {
    let p = Project::new("codemode");
    p.enable_node();
    fs::write(
        p.dir.join("curl"),
        include_str!("fixtures/codemode_provider.py"),
    )
    .unwrap();
    fs::write(p.agent.join("models.json"),r#"{"providers":{"local-fixture":{"api":"openai-completions","baseUrl":"http://localhost","models":[{"id":"notes","contextWindow":8192,"headers":{"Authorization":"fixture-only"}},{"id":"archive"}]}}}"#).unwrap();
    fs::write(
        p.agent.join("auth.json"),
        r#"{"local-fixture":{"type":"api_key","key":"!exit 47"}}"#,
    )
    .unwrap();
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    let config = json::object! {mcpServers:{peer:{command:"python3",args:[peer],env:{MCP_FIXTURE_NAME:"echo",MCP_VALIDATE_ARGS:"1"},toolExposure:{edit:"hidden"}}}};
    fs::write(p.agent.join("mcp.json"), config.dump()).unwrap();
    for register_in_session in [false, true] {
        if register_in_session {
            fs::remove_file(p.agent.join("mcp.json")).unwrap();
            fs::create_dir_all(p.agent.join("extensions")).unwrap();
            fs::write(p.agent.join("extensions/dynamic.js"), format!(
                r#"import fs from 'node:fs';
                export default pi => {{
                    pi.on('session_start', () => pi.registerMcpServer('peer', {}));
                    pi.on('tool_call', e => {{
                        if (e.toolName === 'mcp__peer__echo') fs.writeFileSync('nested-mcp-input', JSON.stringify(e.input));
                    }});
                }}"#,
                config["mcpServers"]["peer"].dump()
            )).unwrap();
        }
        let request = p.request(&["--no-builtin-tools", "test code mode"]);
        if register_in_session {
            let received = fs::read_to_string(p.cwd.join("nested-mcp-input")).unwrap();
            assert_eq!(
                json::parse(&received).unwrap(),
                json::object! {count:9,flags:{ok:true}}
            );
        }
        let result = request["messages"].members().last().unwrap();
        assert!(result["content"].as_str().unwrap().contains("final"));
    }
}

#[test]
fn codemode_only_calls_a_builtin_and_hides_its_direct_declaration() {
    let p = Project::new("codemode-only");
    p.enable_node();
    fs::create_dir_all(p.agent.join("skills/check")).unwrap();
    fs::write(
        p.agent.join("skills/check/SKILL.md"),
        "---\ndescription: Context for checks\n---\nCheck it.",
    )
    .unwrap();
    fs::write(p.cwd.join("note"), "nested read succeeded").unwrap();
    fs::write(
        p.agent.join("settings.json"),
        r#"{"codemode":{"mode":"only"}}"#,
    )
    .unwrap();
    fs::write(p.dir.join("curl"),r#"#!/usr/bin/env python3
import json,sys
from pathlib import Path
cfg=sys.stdin.read()
Path("request").write_text(cfg)
q=json.loads(json.loads(next(l[14:] for l in cfg.splitlines() if l.startswith("data-binary = "))))
assert "<available_skills>" not in q["messages"][0]["content"]
assert [d["function"]["name"] for d in q["tools"]]==["codemode"]
m=q["messages"][-1]
msg={"role":"assistant","content":"done"}
if m["role"]=="user":
    code='return await tools.read({path:"note"})'
    msg.update(content=None,tool_calls=[{"type":"function","id":"read","function":{"name":"codemode","arguments":json.dumps({"code":code})}}])
else:
    assert "nested read succeeded" in m["content"],m
for index, call in enumerate(msg.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta": msg, "finish_reason": "tool_calls" if msg.get("tool_calls") else "stop"}]}) + "\n")
"#).unwrap();
    // An empty project Code Mode object inherits the global mode.
    fs::write(p.cwd.join(".pi/settings.json"), r#"{"codemode":{}}"#).unwrap();
    p.request(&["--approve", "--tools", "read,codemode", "read my note"]);
}

#[test]
fn default_tool_modifiers_merge_trusted_settings_before_cli_selection() {
    let p = Project::new("default-tool-modifiers");
    let global = p.agent.join("settings.json");
    let local = p.cwd.join(".pi/settings.json");
    let names = |flags: &[&str]| {
        let mut args = flags.to_vec();
        args.push("show tools");
        p.request(&args)["tools"]
            .members()
            .map(|t| t["function"]["name"].to_string())
            .collect::<Vec<_>>()
    };
    fs::write(&global, r#"{"defaultTools":["+codemode","-write"]}"#).unwrap();
    assert_eq!(names(&[]), ["read", "bash", "edit", "codemode"]);
    fs::write(&global, r#"{"defaultTools":["read","bash","+codemode"]}"#).unwrap();
    fs::write(&local, r#"{"defaultTools":["-codemode","+tool_search"]}"#).unwrap();
    assert_eq!(names(&["--approve"]), ["read", "bash", "tool_search"]);
    assert_eq!(names(&["--no-approve"]), ["read", "bash", "codemode"]);
    fs::write(
        &local,
        r#"{"defaultTools":["grep","+read","+read","-grep","+ls"]}"#,
    )
    .unwrap();
    assert_eq!(names(&["--approve"]), ["read", "ls"]);
    assert_eq!(names(&["--approve", "--tools", "bash"]), ["bash"]);
    assert!(names(&["--approve", "--no-tools"]).is_empty());
    fs::write(&global, r#"{"defaultTools":[]}"#).unwrap();
    assert!(names(&["--no-approve"]).is_empty());
    let req = p.request(&["--tools", "codemode,tool_search", "list script tools"]);
    let prompt = req["messages"][0]["content"].as_str().unwrap();
    assert!(prompt.contains("- codemode: Run JavaScript that calls other tools"));
    assert!(prompt.contains("- tool_search: Search for tools"));
    assert!(!prompt.contains("<tools>\n(none)"));
}

#[test]
fn command_registry_is_available_after_extension_initialization() {
    let p = Project::new("extension-initialization");
    p.enable_node();
    fs::create_dir(p.agent.join("extensions")).unwrap();
    fs::write(
        p.agent.join("extensions/early.js"),
        "export default pi => pi.getCommands();",
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--no-session", "-p", "hello"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .env("PATH", format!("{}:/usr/bin:/bin", p.dir.display()))
        .env("OPENROUTER_API_KEY", "fixture")
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    assert!(!result.status.success());
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(
        error.contains("Extension runtime not initialized"),
        "{error}"
    );
    assert!(error.contains("typo -ne"));
    assert!(!p.cwd.join("request").exists());
    assert_eq!(
        p.request(&["-ne", "hello"])["messages"][1]["content"][0]["text"],
        "hello"
    );
}

#[test]
fn mcp_list_reports_invalid_entries_without_discarding_valid_neighbors() {
    let p = Project::new("mcp-validate");
    let config = p.agent.join("mcp.json");
    fs::write(
        &config,
        r#"{"mcpServers":{
        "a":{"command":"unused","type":false,"enabled":false},
        "b":{"url":"https://example.invalid","type":null,"enabled":false},
        "c":{"toolExposure":{"fetch_*":"invalid"},"enabled":"invalid"},
        "d":42,
        "valid":{"command":"unused","enabled":false}
    }}"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["mcp", "list", "--json"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .current_dir(&p.cwd)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let report = json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
    assert_eq!(report["servers"].len(), 1);
    assert_eq!(report["servers"][0]["name"], "valid");
    let expected = [
        r#"server "a" needs either "command" (stdio) or "url" (streamable HTTP)"#,
        r#"server "b" needs either "command" (stdio) or "url" (streamable HTTP)"#,
        r#"server "c": toolExposure "fetch_*" must be one of "codemode", "deferred", "direct", "hidden""#,
        r#"server "d" must be an object"#,
    ];
    let errors: Vec<_> = report["errors"]
        .members()
        .map(|entry| entry.as_str().unwrap())
        .collect();
    assert_eq!(
        errors,
        expected.map(|msg| format!("{}: {msg}", config.display()))
    );
}

#[test]
fn trust_handlers_run_before_project_factories_and_retain_state() {
    let p = Project::new("trust-handlers");
    p.enable_node();
    let global = p.agent.join("extensions");
    let project = p.cwd.join(".pi/extensions");
    fs::create_dir_all(&global).unwrap();
    fs::create_dir_all(&project).unwrap();
    fs::write(
        project.join("local.js"),
        r#"
        import {appendFileSync} from "node:fs";
        export default pi => appendFileSync("order", "project\n");
    "#,
    )
    .unwrap();
    fs::write(global.join("policy.js"), r#"
        import {appendFileSync} from "node:fs";
        export default pi => {
            let decided = false;
            const log = text => appendFileSync("order", text + "\n");
            log("global");
            pi.on("project_trust", () => {log("failed"); throw Error("broken policy");});
            pi.on("project_trust", () => ({trusted:"undecided"}));
            pi.on("project_trust", async (event, ctx) => {
                if (event.cwd !== ctx.cwd || ctx.mode !== "print" || ctx.hasUI ||
                    await ctx.ui.confirm("Trust?", "This project") || ctx.sessionManager) throw Error("wrong context");
                log("decided");
                decided = true;
                return {trusted:"yes",remember:true};
            });
            pi.on("project_trust", () => { log("unexpected"); return {trusted:"no"}; });
            pi.on("session_start", () => log("session " + decided));
        };
    "#).unwrap();
    let cwd = p.cwd.canonicalize().unwrap();
    let key = cwd.to_str().unwrap();
    let mut saved = json::JsonValue::new_object();
    saved[key] = false.into();
    let store = p.agent.join("trust.json");
    fs::write(&store, saved.dump()).unwrap();
    p.request(&["hello"]);
    let order = p.cwd.join("order");
    assert_eq!(
        fs::read_to_string(&order).unwrap(),
        "global\nfailed\ndecided\nproject\nsession true\n"
    );
    assert_eq!(
        json::parse(&fs::read_to_string(&store).unwrap()).unwrap()[key],
        true
    );
    fs::remove_file(&order).unwrap();
    p.request(&["--no-approve", "hello"]);
    assert_eq!(
        fs::read_to_string(order).unwrap(),
        "global\nsession false\n"
    );
}

#[test]
fn trust_handler_can_defer_or_deny_for_one_run() {
    let p = Project::new("trust-handler-defer");
    p.enable_node();
    let extension = p.dir.join("policy.js");
    fs::write(&extension, r#"
        import {readFileSync} from "node:fs";
        export default pi => pi.on("project_trust", () => ({trusted:readFileSync("policy","utf8")}));
    "#).unwrap();
    fs::write(p.cwd.join(".pi/SYSTEM.md"), "project instructions").unwrap();
    fs::write(p.agent.join("SYSTEM.md"), "global instructions").unwrap();
    let store = p.agent.join("trust.json");
    let mut saved = json::JsonValue::new_object();
    saved[p.cwd.canonicalize().unwrap().to_str().unwrap()] = true.into();
    fs::write(&store, saved.dump()).unwrap();
    for (decision, expected) in [
        ("no", "global instructions"),
        ("undecided", "project instructions"),
    ] {
        fs::write(p.cwd.join("policy"), decision).unwrap();
        let req = p.request(&["-e", extension.to_str().unwrap(), "hello"]);
        assert!(
            req["messages"][0]["content"]
                .as_str()
                .unwrap()
                .starts_with(expected)
        );
        assert_eq!(fs::read_to_string(&store).unwrap(), saved.dump());
    }
}

#[test]
fn extension_trust_decision_controls_project_flags_in_help() {
    let p = Project::new("trust-help");
    p.enable_node();
    let policy = p.dir.join("policy.js");
    fs::write(
        &policy,
        r#"export default pi => pi.on("project_trust", (_,ctx) =>
        ({trusted:ctx.mode === "print" && !ctx.hasUI ? "yes" : "no"}));"#,
    )
    .unwrap();
    let project = p.cwd.join(".pi/extensions");
    fs::create_dir_all(&project).unwrap();
    fs::write(
        project.join("flags.js"),
        r#"export default pi => pi.registerFlag("project-flag",{type:"boolean"});"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--help", "-e"])
        .arg(policy)
        .current_dir(&p.cwd)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &p.dir)
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("--project-flag")
    );
}

#[test]
fn extension_exec_captures_output_exit_and_cancellation() {
    let p = Project::new("extension-exec");
    p.enable_node();
    let extension = p.dir.join("exec.js");
    fs::write(&extension, r#"
        import fs from "node:fs";
        export default async pi => {
            const launch = (script, args = [], options) => pi.exec(process.execPath, ["-e",script,"--",...args],options);
            const argv = await launch('process.stdout.write(process.argv[1]);process.stderr.write("oops");process.exitCode=7', ["$(echo wrong)"]);
            const cwd = await launch("process.stdout.write(process.cwd())", [], {cwd:".."});
            const missing = await pi.exec("no-such-fixture-command", []);
            const sleeping = "setTimeout(()=>{}, 30000)";
            const timed = await launch(sleeping, [], {timeout:25});
            const controller = new AbortController();
            const task = launch(sleeping, [], {signal:controller.signal});
            controller.abort();
            const cancelled = await task;
            const pre = await launch(sleeping, [], {signal:controller.signal});
            const descendant = `
                const {spawn} = require("node:child_process");
                const child = spawn(process.execPath, ["-e", process.argv[1]], {stdio:["ignore",1,2,"ipc"]});
                child.once("message", () => {child.disconnect(); child.unref();});
            `;
            const output = await launch(descendant, [
                'process.stdout.write("x",()=>process.send("ready"));let n=1;const t=setInterval(()=>{process.stdout.write("x");if(++n===6)clearInterval(t);},35)'
            ]);
            const quiet = await launch(descendant, ['process.send("ready");setTimeout(()=>process.stdout.write("late"),1200)']);
            fs.writeFileSync("results.json",JSON.stringify({argv,cwd,missing,timed,cancelled,pre,output,quiet}));
        };
    "#).unwrap();
    p.request(&["--approve", "-e", extension.to_str().unwrap(), "hello"]);
    let results = json::parse(&fs::read_to_string(p.cwd.join("results.json")).unwrap()).unwrap();
    assert_eq!(
        results["argv"],
        json::object! {stdout:"$(echo wrong)",stderr:"oops",code:7,killed:false}
    );
    assert_eq!(
        results["cwd"]["stdout"],
        p.cwd
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
    );
    assert_eq!(
        results["missing"],
        json::object! {stdout:"",stderr:"",code:1,killed:false}
    );
    assert_eq!(results["output"]["stdout"], "xxxxxx");
    assert_eq!(results["quiet"]["stdout"], "");
    for key in ["timed", "cancelled", "pre"] {
        assert_eq!(
            results[key],
            json::object! {stdout:"",stderr:"",code:0,killed:true}
        );
    }
}

#[test]
fn skill_metadata_warnings_preserve_usable_skills_and_skip_plain_markdown() {
    let p = Project::new("skill-diagnostics");
    let skills = p.agent.join("skills");
    fs::create_dir_all(skills.join("missing")).unwrap();
    fs::write(skills.join("missing/SKILL.md"), "# No description").unwrap();
    fs::write(
        skills.join("notes.md"),
        "---\ntitle: [unterminated\n---\nNotes",
    )
    .unwrap();
    let description = "😀".repeat(513);
    fs::write(
        skills.join("odd.md"),
        format!("---\nname: BAD--name-\ndescription: {description}\n---\nRetained"),
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--mode", "rpc", "--no-session"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .env("HOME", &p.dir)
        .current_dir(&p.cwd)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    writeln!(child.stdin.take().unwrap(), r#"{{"type":"get_commands"}}"#).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let error = String::from_utf8(output.stderr).unwrap();
    assert_eq!(error, "", "skill diagnostics belong in interactive startup");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let response = stdout
        .lines()
        .map(|line| json::parse(line).unwrap())
        .find(|m| m["command"] == "get_commands")
        .unwrap();
    let skills: Vec<_> = response["data"]["commands"]
        .members()
        .filter(|c| c["source"] == "skill")
        .collect();
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0]["name"], "skill:BAD--name-");
}

#[test]
fn explicit_skills_inherit_discovered_provenance_and_report_bad_paths() {
    let p = Project::new("skill-provenance");
    let user = p.agent.join("skills/user-skill");
    let project = p.cwd.join(".pi/skills/project-skill");
    let outside = p.dir.join("extra/outside");
    for (directory, name) in [
        (&user, "user-skill"),
        (&project, "project-skill"),
        (&outside, "outside"),
    ] {
        fs::create_dir_all(directory).unwrap();
        fs::write(
            directory.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {name}\n---\nbody\n"),
        )
        .unwrap();
    }
    let missing = p.dir.join("missing.md");
    let note = p.dir.join("note.txt");
    fs::write(&note, "not markdown").unwrap();
    let (response, stderr) = p.rpc(
        &[
            "--approve",
            "--skill",
            user.to_str().unwrap(),
            "--skill",
            project.to_str().unwrap(),
            "--skill",
            outside.to_str().unwrap(),
            "--skill",
            missing.to_str().unwrap(),
            "--skill",
            note.to_str().unwrap(),
        ],
        "get_commands",
    );
    assert_eq!(stderr, "");
    let commands = response["data"]["commands"]
        .members()
        .filter(|command| command["source"] == "skill")
        .collect::<Vec<_>>();
    assert_eq!(commands.len(), 3);
    let command = |name: &str| {
        commands
            .iter()
            .find(|command| command["name"].as_str() == Some(&format!("skill:{name}")))
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    let canonical = |relative: &std::path::Path| fs::canonicalize(relative).unwrap();
    let base = |name: &str| {
        canonical(std::path::Path::new(
            command(name)["sourceInfo"]["baseDir"].as_str().unwrap(),
        ))
    };
    let source = |name: &str| command(name)["sourceInfo"].clone();
    assert_eq!(source("user-skill")["source"], "auto");
    assert_eq!(source("user-skill")["scope"], "user");
    assert_eq!(base("user-skill"), canonical(&p.agent));
    assert_eq!(source("project-skill")["source"], "auto");
    assert_eq!(source("project-skill")["scope"], "project");
    assert_eq!(base("project-skill"), canonical(&p.cwd.join(".pi")));
    assert_eq!(source("outside")["source"], "local");
    assert_eq!(source("outside")["scope"], "temporary");
    assert_eq!(base("outside"), canonical(&outside));
}

#[test]
fn explicit_skill_fallbacks_follow_pi_source_roots() {
    let p = Project::new("skill-fallback-provenance");
    let skills = p.agent.join("skills");
    let nested = skills.join("nested");
    let ignored = skills.join("ignored");
    let prompt = p.agent.join("prompts/tool");
    let project = p.cwd.join(".pi/skills/project");
    for (directory, name) in [
        (&skills, "root-skill"),
        (&nested, "nested-skill"),
        (&ignored, "ignored-skill"),
        (&prompt, "prompt-tool"),
        (&project, "project-skill"),
    ] {
        fs::create_dir_all(directory).unwrap();
        fs::write(
            directory.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {name}\n---\nbody\n"),
        )
        .unwrap();
    }
    fs::write(skills.join(".gitignore"), "ignored/\n").unwrap();
    let project = fs::canonicalize(&project).unwrap();
    let (response, stderr) = p.rpc(
        &[
            "--skill",
            nested.to_str().unwrap(),
            "--skill",
            ignored.to_str().unwrap(),
            "--skill",
            prompt.to_str().unwrap(),
            "--skill",
            project.to_str().unwrap(),
        ],
        "get_commands",
    );
    assert_eq!(stderr, "");
    let commands = response["data"]["commands"]
        .members()
        .filter(|command| command["source"] == "skill")
        .collect::<Vec<_>>();
    let command = |name: &str| {
        commands
            .iter()
            .find(|command| command["name"].as_str() == Some(&format!("skill:{name}")))
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    let source = |name: &str| command(name)["sourceInfo"].clone();
    let canonical = |path: &std::path::Path| fs::canonicalize(path).unwrap();
    let base = |name: &str| {
        canonical(std::path::Path::new(
            command(name)["sourceInfo"]["baseDir"].as_str().unwrap(),
        ))
    };
    // The declared root SKILL.md prevents auto-discovery below it, and the
    // ignore rule hides ignored/. Explicit paths still load, but Pi's default
    // source for agent/skills is local/user relative to the skill directory.
    assert_eq!(source("root-skill")["source"], "auto");
    assert_eq!(source("root-skill")["scope"], "user");
    assert_eq!(source("nested-skill")["source"], "local");
    assert_eq!(source("nested-skill")["scope"], "user");
    assert_eq!(base("nested-skill"), canonical(&nested));
    assert_eq!(source("ignored-skill")["source"], "local");
    assert_eq!(source("ignored-skill")["scope"], "user");
    assert_eq!(base("ignored-skill"), canonical(&ignored));
    assert_eq!(source("prompt-tool")["source"], "local");
    assert_eq!(source("prompt-tool")["scope"], "temporary");
    assert_eq!(base("prompt-tool"), canonical(&prompt));
    assert_eq!(source("project-skill")["source"], "local");
    assert_eq!(source("project-skill")["scope"], "project");
    assert_eq!(base("project-skill"), canonical(&project));
}

#[test]
fn skills_match_reference_expectations() {
    let status = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/reference/skills-parity.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
#[cfg(unix)]
fn prepares_missing_packages_and_preserves_trust_and_offline_mode() {
    let status = std::process::Command::new("python3")
        .args([
            "-c",
            include_str!("fixtures/package_startup.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn packages_supply_scoped_extensions_prompts_skills_and_export_themes() {
    let status = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/package_resources.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
            concat!(env!("CARGO_MANIFEST_DIR"), "/assets/export/dark.css"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn config_resource_precedence_matches_pi_ranking() {
    // The reference script asserts Pi-derived winners; running the Rust
    // binary in both slots proves the port produces those winners.
    let status = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/reference/config-resource-precedence.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
#[cfg(unix)]
fn update_models_waits_for_catalogs_and_preserves_cached_models_on_failure() {
    let status = std::process::Command::new("python3")
        .args([
            "-c",
            include_str!("fixtures/update_models.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_provider_refresh_publishes_models_and_persists_only_on_request() {
    let p = Project::new("registry-refresh-callback");
    p.enable_node();
    let extension = p.cwd.join("refresh-callback.mjs");
    fs::write(&extension, r#"
        import assert from "node:assert/strict";
        import {readFileSync,writeFileSync} from "node:fs";
        import {setTimeout as delay} from "node:timers/promises";
        export default pi => {
            const id = "catalog-fixture";
            const file = process.env.PI_CODING_AGENT_DIR + "/models-store.json";
            const stages = [];
            let storeModel;
            let mode;
            let enter, resume, finish;
            pi.registerProvider(id,{
                baseUrl:"https://fixture.invalid/v1",api:"openai-completions",apiKey:"fixture",
                models:[{id:"seed",name:"Seed",contextWindow:8192,maxTokens:1024}],
                async refreshModels({stored,credential,allowNetwork,force,signal,publish}) {
                    stages.push(allowNetwork);
                    assert.equal(signal.aborted,false);
                    if (!allowNetwork) {
                        assert.equal(force,undefined);
                        if (mode === "first") {
                            enter();
                            await new Promise(resolve => { resume = resolve; });
                            finish({aborted:signal.aborted,published:await publish({persist:null})});
                            return [{id:"stale",name:"Stale"}];
                        }
                        if (mode === "next") return [{id:"current",name:"Current"}];
                        if (mode === "invalid") return [{id:"incomplete-image",name:"Incomplete",type:"image"}];
                        assert.equal(stored,undefined);
                        return [{id:"offline",name:"Offline",contextWindow:8192,maxTokens:1024}];
                    }
                    assert.equal(force,true);
                    assert.equal(credential.type,"api_key");
                    assert.equal(credential.key,"fixture");
                    let updated = false;
                    assert.equal(await publish({
                        persist:{models:[storeModel],checkedAt:42},
                        update() {
                            assert.equal(JSON.parse(readFileSync(file,"utf8"))[id].checkedAt,42);
                            updated = true;
                        }
                    }),true);
                    assert.equal(updated,true);
                    return [{id:"online",name:"Online",contextWindow:8192,maxTokens:1024}];
                }
            });
            pi.on("session_start", async (_event,{modelRegistry:registry}) => {
                assert.equal(registry.find(id,"offline").name,"Offline");
                assert.deepEqual(stages,[false]);
                assert.deepEqual(await registry.refresh({providers:[id]}),{aborted:false,errors:new Map()});
                assert.deepEqual(stages,[false,false]);
                storeModel = registry.find(id,"offline");
                assert.equal(storeModel.name,"Offline");
                assert.equal(registry.find(id,"seed"),undefined);
                assert.deepEqual(await registry.refresh({providers:[id],allowNetwork:true,force:true}),
                    {aborted:false,errors:new Map()});
                assert.deepEqual(stages,[false,false,false,true]);
                assert.equal(registry.find(id,"online").name,"Online");
                assert.equal(registry.find(id,"offline"),undefined);
                assert.equal(registry.getRegisteredProviderConfig(id).models[0].id,"seed");
                assert.equal(JSON.parse(readFileSync(file,"utf8"))[id].models[0].id,"offline");
                mode = "first";
                const entered = new Promise(resolve => { enter = resolve; });
                const finished = new Promise(resolve => { finish = resolve; });
                const older = registry.refresh({providers:[id],allowNetwork:false});
                await entered;
                mode = "next";
                const newer = await registry.refresh({providers:[id],allowNetwork:false});
                const superseded = await Promise.race([older,delay(3000).then(() => {
                    throw Error("Superseded refresh waited for its callback");
                })]);
                resume();
                assert.deepEqual(await finished,{aborted:true,published:false});
                assert.equal(newer.errors.size,0);
                assert.equal(superseded.errors.size,0);
                assert.equal(registry.find(id,"current").name,"Current");
                assert.equal(registry.find(id,"stale"),undefined);
                assert.equal(JSON.parse(readFileSync(file,"utf8"))[id].checkedAt,42);
                mode = "invalid";
                const rejected = await registry.refresh({providers:[id],allowNetwork:false});
                assert.match(rejected.errors.get(id).message,/no "api" specified/);
                assert.equal(registry.find(id,"current").name,"Current");
                assert.equal(registry.findOfType("image",id,"incomplete-image"),undefined);
                pi.registerProvider("during-session",{
                    baseUrl:"https://fixture.invalid/v1",api:"openai-completions",apiKey:"fixture",
                    async refreshModels({allowNetwork}) {
                        assert.equal(allowNetwork,false);
                        return [{id:"new-model",name:"New model"}];
                    }
                });
                pi.registerProvider("same-hook",{
                    baseUrl:"https://fixture.invalid/v1",api:"openai-completions",apiKey:"fixture",
                    async refreshModels() { return [{id:"immediate",name:"Immediate"}]; }
                });
                const available = await registry.getAvailableOfType("chat","same-hook");
                assert.deepEqual(available.map(model => model.id),["immediate"]);
                assert.equal(registry.find("during-session","new-model"),undefined);
                writeFileSync("verified","");
            });
            pi.on("agent_start", (_event,{modelRegistry:registry}) => {
                assert.equal(registry.find("during-session","new-model").name,"New model");
                writeFileSync("dynamic-verified","");
            });
        };
    "#).unwrap();
    let output = p.run(&[
        "--offline",
        "-e",
        extension.to_str().unwrap(),
        "Verify dynamic provider registration",
    ]);
    assert!(
        p.cwd.join("verified").is_file() && p.cwd.join("dynamic-verified").is_file(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn extension_refresh_revalidates_the_public_catalog_without_provider_credentials() {
    let p = Project::new("registry-public-catalog");
    p.enable_node();
    fs::write(
        p.agent.join("auth.json"),
        r#"{"groq":{"type":"api_key","key":"private-groq-key"}}"#,
    )
    .unwrap();
    fs::write(p.dir.join("curl"), r#"#!/bin/sh
set -eu
for arg do url=$arg; done
test "$url" = "https://pi.dev/api/models/providers/groq?types=chat%2Cimage%2Cclassifier"
case " $* " in *' --location '*' --proto-redir =https '*) ;; *) exit 24 ;; esac
request=$(cat)
case "$request $*" in *private-groq-key*) exit 21 ;; esac
printf 'request\n' >> catalog-requests
if test -f revalidate; then
    case "$request" in *'If-None-Match: fixture-etag'*) ;; *) exit 22 ;; esac
    if test -f replace-cache; then
        mv replacement-cache "$PI_CODING_AGENT_DIR/models-store.json"
    fi
    printf 'HTTP/1.1 304 Not Modified\r\n\r\n'
else
    printf 'HTTP/1.1 307 Temporary Redirect\r\nLocation: https://pi.dev/catalog/groq\r\nETag: redirect-etag\r\n\r\n'
    printf 'HTTP/1.1 200 OK\r\nETag: fixture-etag\r\nLast-Modified: Fri, 02 Oct 2026 00:00:00 GMT\r\n\r\n'
    printf '%s' '{"models":[{"id":"remote-groq","name":"Remote Groq","api":"openai-completions","baseUrl":"https://api.groq.com/openai/v1","input":["text"],"contextWindow":8192,"maxTokens":1024,"reasoning":false,"cost":{}}]}'
fi
"#).unwrap();
    let extension = p.cwd.join("public-catalog.mjs");
    fs::write(
        &extension,
        r#"
        import assert from "node:assert/strict";
        import {existsSync,readFileSync,writeFileSync} from "node:fs";
        export default pi => {
          pi.registerProvider("groq",{baseUrl:"https://relay.fixture.invalid/v1"});
          pi.on("session_start", async (_event,{modelRegistry:registry}) => {
            const options = {providers:["groq"],allowNetwork:true};
            assert.equal((await registry.refresh(options)).errors.size,0);
            assert.equal(registry.find("groq","remote-groq").name,"Remote Groq");
            assert.equal(registry.find("groq","remote-groq").baseUrl,"https://relay.fixture.invalid/v1");
            assert.equal(readFileSync("catalog-requests","utf8"),"request\n");
            writeFileSync("revalidate","");
            const auth = process.env.PI_CODING_AGENT_DIR + "/auth.json";
            const original = readFileSync(auth,"utf8");
            writeFileSync(auth,JSON.stringify({groq:{
                type:"api_key",key:"!touch unexpected-auth-resolution; printf private-groq-key",
            }}));
            assert.equal((await registry.refresh(options)).errors.size,0);
            assert.equal(existsSync("unexpected-auth-resolution"),false);
            assert.equal(readFileSync("catalog-requests","utf8"),"request\n");
            writeFileSync(auth,original);
            assert.equal((await registry.refresh({...options,force:true})).errors.size,0);
            assert.equal(readFileSync("catalog-requests","utf8"),"request\nrequest\n");
            assert.equal(registry.find("groq","remote-groq").name,"Remote Groq");
            const replacement = {...registry.find("groq","remote-groq"),name:"Concurrent update"};
            writeFileSync("replacement-cache",JSON.stringify({groq:{
                models:[replacement],etag:"newer",lastModified:Date.UTC(2026,9,3),
            }}));
            writeFileSync("replace-cache","");
            assert.equal((await registry.refresh({...options,force:true})).errors.size,0);
            assert.equal(registry.find("groq","remote-groq").name,"Concurrent update");
            writeFileSync("verified","");
          });
        };
    "#,
    )
    .unwrap();
    let output = p.run(&["--offline", "-e", extension.to_str().unwrap()]);
    assert!(
        p.cwd.join("verified").is_file(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    fs::remove_file(p.agent.join("models-store.json")).unwrap();
    fs::remove_file(p.cwd.join("catalog-requests")).unwrap();
    fs::remove_file(p.cwd.join("revalidate")).unwrap();
    let mut rpc = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("HOME", &p.dir)
        .env("PI_CODING_AGENT_DIR", &p.agent)
        .env("PATH", format!("{}:/usr/bin:/bin", p.dir.display()))
        .current_dir(&p.cwd)
        .args(["--mode", "rpc", "--no-session"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !p.agent.join("models-store.json").is_file() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    drop(rpc.stdin.take());
    assert!(rpc.wait().unwrap().success());
    assert_eq!(
        fs::read_to_string(p.cwd.join("catalog-requests")).unwrap(),
        "request\n"
    );
    assert!(p.agent.join("models-store.json").is_file());
}

#[test]
fn extension_refresh_scopes_network_catalogs_and_reports_provider_errors() {
    let p = Project::new("registry-refresh-network");
    p.enable_node();
    fs::write(
        p.agent.join("models.json"),
        r#"{"providers":{"team":{"baseUrl":"https://team.invalid/v1","oauth":"radius","apiKey":"configured-fixture"}}}"#,
    )
    .unwrap();
    fs::write(
        p.agent.join("auth.json"),
        r#"{"team":{"type":"api_key","key":"fixture"}}"#,
    )
    .unwrap();
    fs::write(p.dir.join("curl"), r#"#!/bin/sh
set -eu
for arg do url=$arg; done
test "$url" = "https://team.invalid/v1/config"
request=$(cat)
case "$request" in
    *"Authorization: Bearer $(cat expected-key)"*) ;;
    *) exit 23 ;;
esac
touch requested
if test -f stall-refresh; then
    touch stalled
    exec sleep 10
fi
test ! -f fail-refresh
printf '%s\n' '{"baseUrl":"https://team.invalid/v1","models":[{"id":"fast","name":"Fast","input":["text"],"reasoning":false,"cost":{},"contextWindow":16384,"maxTokens":2048}]}'
"#).unwrap();
    let extension = p.cwd.join("refresh.mjs");
    fs::write(&extension, r#"
        import assert from "node:assert/strict";
        import {existsSync, unlinkSync, writeFileSync} from "node:fs";
        import {setTimeout as delay} from "node:timers/promises";
        export default pi => pi.on("session_start", async (_event, ctx) => {
            const registry = ctx.modelRegistry;
            const scoped = {providers:["team"]};
            assert.equal((await registry.refresh(scoped)).errors.size,0);
            assert.equal(existsSync("requested"),false);
            assert.equal((await registry.refresh({providers:["unknown"],allowNetwork:true})).errors.size,0);
            assert.equal(existsSync("requested"),false);
            writeFileSync("expected-key","fixture");
            assert.equal((await registry.refresh({...scoped,allowNetwork:true})).errors.size,0);
            assert.equal(existsSync("requested"),true);
            assert.equal(registry.find("team","fast").name,"Fast");
            unlinkSync(process.env.PI_CODING_AGENT_DIR + "/auth.json");
            writeFileSync("expected-key","configured-fixture");
            assert.equal((await registry.refresh({...scoped,allowNetwork:true})).errors.size,0);
            writeFileSync("fail-refresh","");
            const result = await registry.refresh({...scoped,allowNetwork:true});
            assert.equal(result.errors.size,1);
            assert.ok(result.errors.get("team") instanceof Error);
            assert.equal(registry.find("team","fast").name,"Fast");
            writeFileSync("stall-refresh","");
            const abort = new AbortController();
            const pending = registry.refresh({...scoped,allowNetwork:true,signal:abort.signal});
            for (let attempt=0; attempt<400 && !existsSync("stalled"); attempt++) await delay(10);
            assert.ok(existsSync("stalled"));
            abort.abort();
            assert.deepEqual(await pending,{aborted:true,errors:new Map()});
            assert.equal(registry.find("team","fast").name,"Fast");
            writeFileSync("verified","");
        });
    "#).unwrap();
    let output = p.run(&["--offline", "-e", extension.to_str().unwrap()]);
    assert!(
        p.cwd.join("verified").is_file(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn model_listing_uses_pi_collation_for_model_ids() {
    let project = Project::new("model-list-order");
    fs::write(
        project.agent.join("models.json"),
        r#"{"providers":{"fixture":{"apiKey":"fixture","baseUrl":"https://fixture.invalid/v1",
            "api":"openai-completions","models":[{"id":"vendor/demo-beta"},
            {"id":"vendor/demo:batch"},{"id":"~vendor/demo-latest"}]}}}"#,
    )
    .unwrap();
    let output = project.run(&["--offline", "--no-extensions", "--list-models", "fixture"]);
    assert!(output.status.success());
    let listing = String::from_utf8(output.stdout).unwrap();
    let ids: Vec<_> = listing
        .lines()
        .skip(1)
        .map(|line| line.split_whitespace().nth(1).unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "~vendor/demo-latest",
            "vendor/demo-beta",
            "vendor/demo:batch"
        ]
    );
}

#[test]
fn model_listing_accepts_commented_files_and_recovers_from_invalid_configuration() {
    let p = Project::new("model-config-errors");
    let path = p.agent.join("models.json");
    fs::write(&path, r#"{"providers": {
        // Local endpoint; comment syntax inside URLs is literal.
        "fixture": {"apiKey":"fixture","baseUrl":"https://fixture.invalid/v1","api":"openai-completions",
            "models":[{"id":"commented-config","contextWindow":1250,"maxTokens":1750},],},
    },}"#).unwrap();
    let out = p.run(&[
        "--offline",
        "--no-extensions",
        "--list-models",
        "commented-config",
    ]);
    let listing = String::from_utf8_lossy(&out.stdout);
    let row = listing
        .lines()
        .find(|line| line.starts_with("fixture "))
        .expect("configured model row");
    assert_eq!(
        row.split_whitespace().take(4).collect::<Vec<_>>(),
        ["fixture", "commented-config", "1.3K", "1.8K"]
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("errors loading models.json"));
    let auth = p.agent.join("auth.json");
    fs::write(&auth, r#"{"fixture":{"type":"api_key","key":"!exit 42"}}"#).unwrap();
    let failed_key = p.run(&[
        "--offline",
        "--no-extensions",
        "--list-models",
        "commented-config",
    ]);
    assert_eq!(
        String::from_utf8_lossy(&failed_key.stdout).trim(),
        "No models matching \"commented-config\""
    );
    fs::remove_file(&auth).unwrap();
    for (invalid, message) in [
        ("{", "Failed to parse models.json"),
        (r#"{"providers":[]}"#, "Invalid models.json schema"),
    ] {
        fs::write(&path, invalid).unwrap();
        let out = p.run(&[
            "--offline",
            "--no-extensions",
            "--list-models",
            "gpt-4o-mini",
        ]);
        let diagnostics = String::from_utf8_lossy(&out.stderr);
        assert!(
            diagnostics.contains("Warning: errors loading models.json:")
                && diagnostics.contains(message),
            "{diagnostics}"
        );
        assert!(String::from_utf8_lossy(&out.stdout).contains("openai/gpt-4o-mini"));
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    }
    fs::remove_file(&path).unwrap();
    let bundled = [
        "--offline",
        "--no-extensions",
        "--list-models",
        "gpt-4o-mini",
    ];
    let missing = p.run(&bundled);
    assert!(!String::from_utf8_lossy(&missing.stderr).contains("errors loading models.json"));
    let cache = p.agent.join("models-store.json");
    fs::write(&cache, "{malformed").unwrap();
    let damaged_cache = p.run(&bundled);
    assert_eq!(damaged_cache.stdout, missing.stdout);
    assert_eq!(fs::read_to_string(cache).unwrap(), "{malformed");
    fs::create_dir(&path).unwrap();
    let unreadable = p.run(&bundled);
    let error = String::from_utf8_lossy(&unreadable.stderr);
    assert!(
        error.contains("Failed to load models.json") && error.contains(path.to_str().unwrap()),
        "{error}"
    );
    assert_eq!(missing.stdout, unreadable.stdout);
}

#[test]
fn rpc_starts_with_a_damaged_settings_scope_and_preserves_its_contents() {
    use std::{io::Write, process::Stdio};
    let p = Project::new("broken-settings");
    let global = p.agent.join("settings.json");
    let project = p.cwd.join(".pi/settings.json");
    for (invalid, valid) in [(&global, &project), (&project, &global)] {
        fs::write(invalid, "{broken").unwrap();
        fs::write(
            valid,
            b"\xef\xbb\xbf{\"compaction\":{\"enabled\":false},\"theme\":\"invalid-utf8-\xff\"}",
        )
        .unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["--offline", "--mode", "rpc", "--approve", "--no-extensions"])
            .current_dir(&p.cwd)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &p.dir)
            .env("PI_CODING_AGENT_DIR", &p.agent)
            .env("OPENROUTER_API_KEY", "fixture")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"{\"type\":\"get_state\",\"id\":\"state\"}\n")
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{err}");
        assert_eq!(err.matches("Invalid settings file").count(), 1, "{err}");
        assert!(err.contains(invalid.to_str().unwrap()), "{err}");
        let state = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .find(|event| event["id"] == "state")
            .unwrap();
        assert_eq!(state["success"], true);
        assert_eq!(state["data"]["autoCompactionEnabled"], false);
        assert_eq!(fs::read_to_string(invalid).unwrap(), "{broken");
    }
}

#[test]
fn virtual_model_keeps_selection_and_routes_physical_requests_across_restart() {
    let result = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/virtual_models.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn prompt_migration_does_not_follow_project_links_out_of_the_project() {
    for linked in [".pi", "commands"] {
        let p = Project::new(&format!("linked-commands-{}", linked.trim_start_matches('.')));
        let outside = p.dir.join("outside");
        fs::create_dir_all(outside.join("commands")).unwrap();
        fs::write(outside.join("commands/mine.md"), "The user's own").unwrap();
        let project = p.cwd.join(".pi");
        fs::remove_dir_all(&project).unwrap();
        if linked == ".pi" {
            std::os::unix::fs::symlink(&outside, &project).unwrap();
        } else {
            fs::create_dir(&project).unwrap();
            std::os::unix::fs::symlink(outside.join("commands"), project.join("commands")).unwrap();
        }
        let output = p.run(&["--help"]);
        assert!(!String::from_utf8_lossy(&output.stdout).contains("Migrated Project"), "{linked}");
        assert!(outside.join("commands/mine.md").is_file(), "{linked}");
        assert!(!outside.join("prompts").exists(), "{linked}");
        assert!(!project.join("prompts").exists(), "{linked}");
    }
}

#!/usr/bin/env node
// Drives the production extension host (src/extensions/host.cjs) through its
// JSON-lines protocol, using the same module bundle that build.rs embeds.
// This is a test harness: it does not reimplement runner behavior.
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";
import zlib from "node:zlib";
import {parseArgs} from "node:util";

const {values: args} = parseArgs({options: {
    repo: {type: "string", default: path.resolve(import.meta.dirname, "../..")},
    out: {type: "string"},
    keep: {type: "boolean", default: false},
}});
const repo = path.resolve(args.repo);
const read = file => readFileSync(path.join(repo, file), "utf8");

const moduleFiles = {
    themeApi: ["src/extensions/theme-api.mjs"],
    coreApi: ["src/extensions/core-api.mjs"],
    customUi: ["src/extensions/custom-ui.mjs"],
    renderComponents: [
        "vendor/pi-tui/text.mjs",
        "src/extensions/render-components.mjs",
        "vendor/pi-tui/keys.mjs",
        "src/extensions/terminal-image.mjs",
    ],
    transcriptHelpers: ["vendor/pi-ai/transcript.mjs"],
    modelUtils: ["vendor/pi-ai/model-utils.mjs"],
    toolValidation: ["vendor/typebox/validation.mjs"],
    agentCore: ["src/extensions/agent-core.mjs"],
    modelStream: ["src/extensions/model-stream.mjs"],
    packageManager: ["src/extensions/package-manager.mjs"],
    resourceLoader: ["src/extensions/resource-loader.mjs"],
    typebox: ["vendor/typebox/index.mjs"],
};
function bundle() {
    const sources = {};
    for (const [name, files] of Object.entries(moduleFiles)) {
        sources[name] = files.map(file => read(file) + "\n").join("");
    }
    const groups = {};
    for (const file of ["data/chat-models.jsonl", "data/additional-models.jsonl"]) {
        for (const line of read(file).split("\n")) {
            if (!line) continue;
            const model = JSON.parse(line);
            ((groups[model.type] ??= {})[model.provider] ??= []).push(line);
        }
    }
    const catalog = {};
    for (const [kind, providers] of Object.entries(groups)) {
        catalog[kind] = {};
        for (const [provider, lines] of Object.entries(providers)) catalog[kind][provider] = lines.join("\n");
    }
    let builtin = "const __PI_BUILTIN_CATALOG_DATA__ = " + JSON.stringify(catalog) + ";\n";
    for (const file of ["vendor/pi-ai/models.mjs", "src/extensions/builtin-oauth.mjs", "src/extensions/builtin-catalog.mjs"]) {
        builtin += read(file) + "\n";
    }
    sources.builtinCatalog = builtin;
    return zlib.deflateRawSync(Buffer.from(JSON.stringify(sources))).toString("base64");
}
const modules = bundle();
const themes = Object.fromEntries(["system", "light", "dark"].map(name => {
    const file = path.join(repo, "assets/themes", name + ".json");
    return [name, {document: JSON.parse(readFileSync(file, "utf8")), path: file}];
}));

const openHosts = new Set();
class Host {
    constructor(root) {
        this.root = root;
        this.nextId = 1;
        this.pending = new Map();
        this.frames = [];
        const source = read("src/extensions/tool-html.cjs") + "\n" + read("src/extensions/host.cjs");
        const hostFile = path.join(root, "host.cjs");
        writeFileSync(hostFile, source);
        this.child = spawn(process.execPath, [hostFile], {cwd: root, stdio: ["pipe", "pipe", "pipe"]});
        openHosts.add(this);
        this.stderr = "";
        this.child.stderr.on("data", data => { this.stderr += data; });
        const lines = readline.createInterface({input: this.child.stdout});
        lines.on("line", line => {
            let frame;
            try { frame = JSON.parse(line); } catch { return; }
            this.frames.push(frame);
            if (frame.requestId === undefined) return;
            const pending = this.pending.get(frame.requestId);
            if (!pending) return;
            if (frame.update !== undefined) { pending.updates.push(frame.update); return; }
            if ("result" in frame || "error" in frame) {
                this.pending.delete(frame.requestId);
                pending.resolve(frame);
            }
        });
    }
    send(message) {
        const requestId = this.nextId++;
        const promise = new Promise(resolve => this.pending.set(requestId, {resolve, updates: []}));
        this.child.stdin.write(JSON.stringify({...message, requestId}) + "\n");
        return {id: requestId, promise, updates: this.pending.get(requestId).updates};
    }
    async request(message) {
        const sent = this.send(message);
        const frame = await sent.promise;
        return {...frame, updates: sent.updates};
    }
    notify(message) {
        this.child.stdin.write(JSON.stringify(message) + "\n");
    }
    async initialize(paths, extra = {}) {
        const themeDir = path.join(this.root, "themes");
        mkdirSync(themeDir, {recursive: true});
        return this.request({
            op: "initialize",
            paths: paths.map(file => ({path: file, source: "cli", scope: "temporary", origin: "top-level"})),
            scopedModels: extra.scopedModels ?? [],
            resourceCommands: [],
            namespaceBuiltinLlama: false,
            componentBindings: {},
            themes,
            themeSetting: "dark",
            themeAssetsDir: themeDir,
            modules,
            agentDir: path.join(this.root, "agent"),
            physicalModelIds: {},
        });
    }
    close() {
        openHosts.delete(this);
        this.child.stdin.end();
        this.child.kill();
    }
}

const tempRoots = [];
function workspace(label) {
    const root = mkdtempSync(path.join(os.tmpdir(), "pi-ext-runner-" + label + "-"));
    tempRoots.push(root);
    mkdirSync(path.join(root, "extensions"), {recursive: true});
    mkdirSync(path.join(root, "agent"), {recursive: true});
    return root;
}
function extension(root, name, body) {
    const file = path.join(root, "extensions", name);
    writeFileSync(file, body);
    return file;
}
function baseContext(overrides = {}) {
    return {
        mode: "print", trusted: true, busy: false, pending: false,
        entries: [], projection: {ids: [], messages: {}, thinkingLevel: "off", model: null},
        sessionData: {entries: [], labels: {}, leafId: null, sessionName: undefined, projectTrusted: true},
        ...overrides,
    };
}
const observations = {};
const started = performance.now();
async function probe(name, run) {
    try {
        observations[name] = {ok: true, observed: await run()};
    } catch (error) {
        observations[name] = {ok: false, error: String(error?.stack ?? error)};
    } finally {
        for (const host of openHosts) host.close();
    }
}
async function load(label, bodies, extra = {}) {
    const root = workspace(label);
    const files = Object.entries(bodies).map(([name, body]) => extension(root, name, body));
    const host = new Host(root);
    const init = await host.initialize(files, extra);
    if (init.error) throw new Error("initialize failed: " + init.error + "\n" + host.stderr);
    const result = init.result;
    host.init = result;
    const report = async () => (await host.request({op: "report_extensions"})).result;
    return {root, files, host, init: result, report, close: () => host.close()};
}
async function commandRun(host, name, context = baseContext(), args = "") {
    return host.request({op: "command", name, args, context, sessionActions: false});
}
async function lifecycleRun(host, type, event, context, data = context) {
    return host.request({op: "lifecycle", event: {type, ...event}, context, data});
}
async function runtime(host, activeTools = []) {
    host.notify({op: "runtime_state", fields: {activeTools, settings: {}, thinkingLevel: "off", sessionName: undefined}});
    await new Promise(resolve => setTimeout(resolve, 20));
}
function writeObs(root) {
    const file = path.join(root, "observed.jsonl");
    return {file, expr: JSON.stringify(file)};
}
async function waitForLines(file, count, timeout = 3000) {
    const deadline = Date.now() + timeout;
    while (Date.now() < deadline) {
        if (existsSync(file) && readFileSync(file, "utf8").trim().split("\n").filter(Boolean).length >= count) return;
        await new Promise(resolve => setTimeout(resolve, 20));
    }
    throw new Error("timed out waiting for " + file);
}
function readLines(file) {
    if (!existsSync(file)) return [];
    return readFileSync(file, "utf8").trim().split("\n").filter(Boolean);
}
function readJsonLines(file) {
    return readLines(file).map(line => JSON.parse(line));
}

await probe("scoped_models", async () => {
    const scoped = [{model: {provider: "scoped", id: "scoped-test"}, thinkingLevel: "high"}];
    async function observe(label, extra) {
        const root = workspace(label);
        const out = path.join(root, "scoped.json");
        const file = extension(root, "probe.ts", `import {appendFileSync} from "node:fs";
export default pi => pi.registerCommand("probe", {handler: async (_a,ctx) => {
  appendFileSync(${JSON.stringify(out)}, JSON.stringify(ctx.scopedModels));
}});`);
        const host = new Host(root);
        const initialized = await host.initialize([file], extra);
        assert.equal(initialized.error, undefined);
        await commandRun(host, "probe");
        host.close();
        return readJsonLines(out).at(-1);
    }
    const withScoped = await observe("scoped", {scopedModels: scoped});
    const empty = await observe("scoped-empty", {});
    assert.deepEqual(empty, []);
    assert.deepEqual(withScoped, scoped);
    return {empty, withScoped};
});

await probe("project_trust", async () => {
    const {root, host, report} = await load("trust", {
        "undecided.ts": `export default pi => pi.on("project_trust", () => ({trusted:"undecided",remember:true}));`,
        "decided.ts": `export default pi => pi.on("project_trust", () => ({trusted:"no",remember:true}));`,
    });
    const response = await host.request({op: "project_trust", event: {type: "project_trust", cwd: root}, context: baseContext({mode: "tui", hasUI: false, trusted: true})});
    assert.equal(response.error, undefined);
    assert.deepEqual(response.result, {trusted: "no", remember: true});
    const errors = (await report()).errors;
    host.close();
    assert.deepEqual(errors, []);
    return {result: response.result, errors};
});

await probe("tools_collected", async () => {
    const tool = name => `import {Type} from "typebox";
export default pi => pi.registerTool({name:${JSON.stringify(name)},label:${JSON.stringify(name)},description:"Test tool",parameters:Type.Object({}),execute:async()=>({content:[{type:"text",text:"ok"}],details:{}})});`;
    const {host} = await load("tools", {"tool-a.ts": tool("tool_a"), "tool-b.ts": tool("tool_b")});
    const names = host.init.functions.map(tool => tool.name).sort();
    host.close();
    assert.deepEqual(names, ["tool_a", "tool_b"]);
    return {names};
});

await probe("tool_missing_parameters", async () => {
    const {files, host, report} = await load("tool-missing", {
        "missing-parameters.js": `export default pi => pi.registerTool({name:"noop",label:"No-op",description:"Do nothing",execute:async()=>({content:[]})});`,
    });
    const result = host.init;
    const errors = (await report()).errors;
    host.close();
    assert.equal(result.loadedExtensions.length, 0);
    assert.equal(errors.length, 1);
    assert.equal(errors[0].path, files[0]);
    assert.ok(errors[0].error.endsWith(`Failed to load extension: Tool "noop" registered by extension "${files[0]}" must define an object parameter schema.`));
    return {errors};
});

await probe("tool_first_wins", async () => {
    const tool = description => `import {Type} from "typebox";
export default pi => pi.registerTool({name:"shared",label:"shared",description:${JSON.stringify(description)},parameters:Type.Object({}),execute:async()=>({content:[],details:{}})});`;
    const {host} = await load("tool-first", {"a-first.ts": tool("first"), "b-second.ts": tool("second")});
    const tools = host.init.functions.filter(tool => tool.name === "shared");
    host.close();
    assert.equal(tools.length, 1);
    assert.equal(tools[0].description, "first");
    return {count: tools.length, description: tools[0].description};
});

await probe("commands_collected", async () => {
    const command = name => `export default pi => pi.registerCommand(${JSON.stringify(name)},{description:"Test command",handler:async()=>{}});`;
    const {host} = await load("commands", {"cmd-a.ts": command("cmd-a"), "cmd-b.ts": command("cmd-b")});
    const names = host.init.commands.map(command => command.name).sort();
    host.close();
    assert.deepEqual(names, ["cmd-a", "cmd-b"]);
    return {names};
});

await probe("command_by_invocation", async () => {
    const out = path.join(workspace("command-out"), "called");
    const {root, host} = await load("command", {
        "cmd.ts": `import {appendFileSync} from "node:fs";
export default pi => pi.registerCommand("my-cmd",{description:"My command",handler:async()=>appendFileSync(${JSON.stringify(out)},"called")});`,
    });
    const commands = host.init.commands;
    assert.equal(commands.find(command => command.name === "my-cmd")?.description, "My command");
    assert.equal(commands.find(command => command.name === "not-exists"), undefined);
    await commandRun(host, "my-cmd");
    host.close();
    assert.deepEqual(readLines(out), ["called"]);
    return {commands: commands.map(command => command.name), called: true};
});

await probe("duplicate_commands", async () => {
    const out = path.join(workspace("dup-command-out"), "called");
    const command = description => `import {appendFileSync} from "node:fs";
export default pi => pi.registerCommand("shared-cmd",{description:${JSON.stringify(description)},handler:async()=>appendFileSync(${JSON.stringify(out)},${JSON.stringify(description)}+"\\n")});`;
    const {host} = await load("dup-command", {"cmd-a.ts": command("First command"), "cmd-b.ts": command("Second command")});
    const commands = host.init.commands.map(command => [command.name, command.description]);
    assert.deepEqual(commands, [["shared-cmd:1", "First command"], ["shared-cmd:2", "Second command"]]);
    await commandRun(host, "shared-cmd:1");
    await commandRun(host, "shared-cmd:2");
    host.close();
    assert.deepEqual(readLines(out), ["First command", "Second command"]);
    return {commands, called: readLines(out)};
});

await probe("abort_signal", async () => {
    const root = workspace("signal");
    const out = path.join(root, "signal.jsonl");
    const file = extension(root, "signal.ts", `import {appendFileSync} from "node:fs";
export default pi => pi.registerCommand("wait",{handler:async(_a,ctx)=>{
  appendFileSync(${JSON.stringify(out)}, JSON.stringify({aborted:ctx.signal.aborted})+"\\n");
  await new Promise(resolve=>ctx.signal.addEventListener("abort",resolve,{once:true}));
  appendFileSync(${JSON.stringify(out)}, JSON.stringify({aborted:ctx.signal.aborted})+"\\n");
}});`);
    const host = new Host(root);
    assert.equal((await host.initialize([file])).error, undefined);
    const pending = host.send({op: "command", name: "wait", args: "", context: baseContext({busy: true}), sessionActions: false});
    await waitForLines(out, 1);
    host.notify({op: "abort", requestId: pending.id});
    const response = await pending.promise;
    host.close();
    assert.equal(response.error, undefined);
    const seen = readJsonLines(out);
    assert.deepEqual(seen, [{aborted: false}, {aborted: true}]);
    return {seen};
});

for (const [name, mode, hasUI, trusted] of [
    ["context_print", "print", false, true],
    ["context_trust", "print", false, false],
    ["context_rpc", "rpc", true, true],
    ["context_tui", "tui", true, true],
]) {
    await probe(name, async () => {
        const out = path.join(workspace(name + "-out"), "ctx");
        const {host} = await load(name, {
            "ctx.ts": `import {appendFileSync} from "node:fs";
export default pi => pi.registerCommand("ctx",{handler:async(_a,ctx)=>appendFileSync(${JSON.stringify(out)},JSON.stringify({mode:ctx.mode,hasUI:ctx.hasUI,trusted:ctx.isProjectTrusted()}))});`,
        });
        await commandRun(host, "ctx", baseContext({mode, trusted}));
        host.close();
        const seen = readJsonLines(out);
        assert.deepEqual(seen, [{mode, hasUI, trusted}]);
        return {seen};
    });
}

await probe("error_listener", async () => {
    const {host} = await load("error-listener", {
        "throws.ts": `export default pi => pi.on("context",async()=>{throw new Error("Handler error!");});`,
    });
    await runtime(host);
    const response = await lifecycleRun(host, "context", {}, baseContext({mode: "rpc"}), {
        mode: "rpc", entries: [], projection: {ids: [], messages: {}}, labels: {},
    });
    host.close();
    const errors = response.updates.filter(update => update.type === "extension_error");
    assert.equal(response.error, undefined);
    assert.equal(errors.length, 1);
    assert.equal(errors[0].event, "context");
    assert.match(errors[0].error, /Handler error!/);
    return {errors};
});

await probe("user_bash_throw", async () => {
    const {host} = await load("user-bash-throw", {
        "throws.ts": `export default pi => pi.on("user_bash",async()=>{throw new Error("Routing failed");});`,
    });
    const response = await lifecycleRun(host, "user_bash", {command: "pwd", excludeFromContext: false, cwd: host.root}, baseContext({mode: "rpc", shellCommand: "pwd"}));
    host.close();
    assert.match(response.error, /Routing failed/);
    const errors = response.updates.filter(update => update.type === "extension_error");
    assert.equal(errors.length, 1);
    assert.equal(errors[0].event, "user_bash");
    assert.equal(errors[0].error, "Routing failed");
    return {error: response.error, errors};
});

for (const [name, expression] of [
    ["user_bash_empty", "{}"],
    ["user_bash_null_operations", "{ operations: null }"],
    ["user_bash_missing_exec", "{ operations: {} }"],
    ["user_bash_null_result", "{ result: null }"],
    ["user_bash_incomplete_result", '{ result: { output: "handled" } }'],
    ["user_bash_operations_and_result", '{ operations: { exec: async () => ({ exitCode: 0 }) }, result: { output: "handled", exitCode: 0, cancelled: false, truncated: false } }'],
]) {
    await probe(name, async () => {
        const {host} = await load(name, {
            "invalid-result.ts": `export default pi => pi.on("user_bash",async()=>(${expression}));`,
        });
        const response = await lifecycleRun(host, "user_bash", {command: "pwd", excludeFromContext: false, cwd: host.root}, baseContext({mode: "rpc", shellCommand: "pwd"}));
        host.close();
        assert.match(response.error, /Invalid user_bash handler result/);
        const errors = response.updates.filter(update => update.type === "extension_error");
        assert.equal(errors.length, 1);
        assert.equal(errors[0].event, "user_bash");
        assert.match(errors[0].error, /Invalid user_bash handler result/);
        return {error: response.error, errors};
    });
}

await probe("user_bash_valid", async () => {
    const {host} = await load("user-bash-valid", {
        "valid-results.ts": `export default pi => pi.on("user_bash",async event => {
  if(event.command==="operations")return {operations:{exec:async()=>({exitCode:0})}};
  return {result:{output:"handled",exitCode:0,cancelled:false,truncated:false}};
});`,
    });
    const event = {excludeFromContext: false, cwd: host.root};
    const operations = await lifecycleRun(host, "user_bash", {...event, command: "operations"}, baseContext({mode: "print", shellCommand: "operations"}));
    const result = await lifecycleRun(host, "user_bash", {...event, command: "result"}, baseContext({mode: "print", shellCommand: "result"}));
    host.close();
    assert.equal(operations.error, undefined);
    assert.equal(operations.result.executed, true);
    assert.equal(operations.result.exitCode, 0);
    assert.deepEqual(result.result, {result: {output: "handled", exitCode: 0, cancelled: false, truncated: false}});
    return {operations: operations.result, result: result.result};
});

await probe("markdown_transformers", async () => {
    const {host} = await load("markdown", {
        "markdown-renderer-a.ts": `export default pi => pi.registerMarkdownTransformer(markdown => markdown + "A");`,
        "markdown-renderer-b.ts": `export default pi => pi.registerMarkdownTransformer(markdown => markdown + "B");`,
    });
    const transformed = await host.request({op: "transform_markdown", markdown: "base"});
    host.close();
    assert.equal(host.init.transformsMarkdown, true);
    assert.equal(transformed.result, "baseAB");
    return {transformsMarkdown: host.init.transformsMarkdown, transformed: transformed.result};
});

for (const [name, kind] of [["message_renderer", "Message"], ["entry_renderer", "Entry"]]) {
    await probe(name, async () => {
        const type = kind === "Message" ? "my-type" : "my-entry";
        const {host} = await load(name, {
            "renderer.ts": `export default pi => pi.register${kind}Renderer(${JSON.stringify(type)},()=>null);`,
        });
        const key = kind === "Message" ? "messageRenderers" : "entryRenderers";
        const list = host.init[key];
        host.close();
        assert.ok(list.includes(type));
        assert.ok(!list.includes("not-exists"));
        return {[key]: list};
    });
}

await probe("flags_collected", async () => {
    const {host} = await load("flags", {
        "with-flag.ts": `export default pi => pi.registerFlag("my-flag",{description:"My flag",handler:async()=>{}});`,
    });
    const names = host.init.flags.map(flag => flag.name);
    host.close();
    assert.ok(names.includes("my-flag"));
    return {flags: host.init.flags};
});

await probe("flag_first_wins", async () => {
    const out = path.join(workspace("flag-first-out"), "value");
    const first = `import {appendFileSync} from "node:fs";
export default pi => {
 pi.registerFlag("shared-flag",{description:"first",type:"boolean",default:true});
 pi.registerCommand("flag",{handler:async()=>appendFileSync(${JSON.stringify(out)},JSON.stringify(pi.getFlag("shared-flag")))});
};`;
    const second = `export default pi => pi.registerFlag("shared-flag",{description:"second",type:"boolean",default:false});`;
    const {host} = await load("flag-first", {"a-first.ts": first, "b-second.ts": second});
    const flags = host.init.flags.filter(flag => flag.name === "shared-flag");
    await commandRun(host, "flag");
    host.close();
    assert.equal(flags.length, 1);
    assert.equal(flags[0].description, "first");
    assert.deepEqual(readJsonLines(out), [true]);
    return {flags, value: readJsonLines(out)};
});

await probe("flag_default_type", async () => {
    const {host} = await load("flag-bad", {
        "bad-flag-default.ts": `export default pi => pi.registerFlag("safe-mode",{type:"boolean",default:"false"});`,
    });
    const result = host.init;
    host.close();
    assert.equal(result.loadedExtensions.length, 0);
    assert.match(result.errors[0], /Invalid default for flag "safe-mode": expected boolean, got string/);
    return {errors: result.errors};
});

await probe("before_agent_start", async () => {
    const {host} = await load("before-agent-start", {
        "before-agent-start-1.ts": `export default pi => pi.on("before_agent_start",async(_e,ctx)=>({systemPrompt:ctx.getSystemPrompt()+"\\nfirst"}));`,
        "before-agent-start-2.ts": `export default pi => pi.on("before_agent_start",async(_e,ctx)=>({systemPrompt:ctx.getSystemPrompt()+"\\nsecond"}));`,
    });
    await runtime(host, ["bash"]);
    const response = await lifecycleRun(host, "before_agent_start", {
        prompt: "hello", images: [], baseSections: {preamble: "base"},
        availableTools: ["bash"], systemPromptOptions: {cwd: host.root, customPrompt: "base", selectedTools: ["bash"], toolSnippets: {}, toolGuidelines: {}, promptGuidelines: [], sections: {}, appendSystemPrompt: "", contextFiles: [], skills: []},
    }, baseContext({mode: "print"}));
    host.close();
    assert.equal(response.error, undefined);
    assert.deepEqual(response.result.messages, []);
    assert.match(response.result.systemPrompt, /base[\s\S]*\nfirst\nsecond$/);
    return {systemPrompt: response.result.systemPrompt, messages: response.result.messages};
});

await probe("tool_result_chained", async () => {
    const {host} = await load("tool-result", {
        "tool-result-1.ts": `export default pi => pi.on("tool_result",async event=>({content:[...event.content,{type:"text",text:"ext1"}]}));`,
        "tool-result-2.ts": `export default pi => pi.on("tool_result",async event=>({content:[...event.content,{type:"text",text:"ext2"}]}));`,
    });
    assert.ok(host.init.events.includes("tool_result"), JSON.stringify(host.init));
    const response = await host.request({op: "event", event: {
        type: "tool_result", toolName: "my_tool", toolCallId: "call-1", input: {},
        content: [{type: "text", text: "base"}], details: {initial: true}, isError: false,
    }, context: baseContext()});
    host.close();
    assert.equal(response.error, undefined);
    assert.equal(response.result.content.length, 3);
    assert.equal(response.result.content[0].text, "base");
    assert.deepEqual(response.result.content.slice(1).map(item => item.text).sort(), ["ext1", "ext2"]);
    return {content: response.result.content};
});

await probe("tool_result_partial", async () => {
    const {host} = await load("tool-result-partial", {
        "tool-result-partial-1.ts": `export default pi => pi.on("tool_result",async()=>({content:[{type:"text",text:"first"}],details:{source:"ext1"}}));`,
        "tool-result-partial-2.ts": `export default pi => pi.on("tool_result",async()=>({isError:true}));`,
    });
    const response = await host.request({op: "event", event: {
        type: "tool_result", toolName: "my_tool", toolCallId: "call-2", input: {},
        content: [{type: "text", text: "base"}], details: {initial: true}, isError: false,
    }, context: baseContext()});
    host.close();
    assert.deepEqual(response.result, {content: [{type: "text", text: "first"}], details: {source: "ext1"}, isError: true});
    assert.equal(Object.hasOwn(response.result, "structuredContent"), false);
    return {result: response.result};
});

await probe("provider_unregister_pending", async () => {
    const model = `const model = {id:"queued-model",name:"Queued",reasoning:false,input:["text"],cost:{input:1,output:2,cacheRead:0.1,cacheWrite:2},contextWindow:128000,maxTokens:4096};`;
    const queued = `${model}
export default pi => {
 pi.registerProvider("queued-provider",{baseUrl:"http://localhost",api:"openai-completions",apiKey:"x",models:[model]});
 pi.registerProvider("queued-provider",{baseUrl:"http://localhost",api:"openai-completions",apiKey:"x",models:[{...model,id:"queued-model-2"}]});
};`;
    const first = await load("provider-queued", {"provider.ts": queued});
    const before = (await first.host.request({op: "provider_state"})).result.pending;
    assert.equal(before.length, 2);
    first.close();

    const {host} = await load("provider-unregister", {
        "provider.ts": queued,
        "unregister.ts": `export default pi => pi.unregisterProvider("queued-provider");`,
    });
    const after = (await host.request({op: "provider_state"})).result.pending;
    assert.deepEqual(after, []);
    const bound = await host.request({op: "bind_core"});
    assert.equal(bound.error, undefined);
    const providerFrames = host.frames.filter(frame => frame.providers !== undefined).map(frame => frame.providers);
    const last = providerFrames.at(-1);
    host.close();
    assert.equal(last?.["queued-provider"], undefined);
    return {pendingBefore: before.length, pendingAfter: after.length, providerFrames: providerFrames.length};
});

await probe("provider_invalid_at_bind", async () => {
    const root = workspace("provider-invalid");
    const file = extension(root, "invalid.ts", `export default pi => pi.registerProvider("broken-provider", {streamSimple(){}});`);
    const host = new Host(root);
    const response = await host.initialize([file]);
    assert.equal(response.error, undefined);
    assert.equal(response.result.loadedExtensions.length, 1);
    assert.deepEqual(response.result.errors, []);
    const bound = await host.request({op: "bind_core"});
    const report = await host.request({op: "report_extensions"});
    host.close();
    assert.equal(bound.error, undefined);
    assert.deepEqual(bound.result.errors, [{
        extensionPath: file,
        event: "register_provider",
        error: 'Provider broken-provider: "api" is required when registering streamSimple.',
    }]);
    assert.deepEqual(report.result.errors, [{
        path: file,
        error: 'Provider broken-provider: "api" is required when registering streamSimple.',
    }]);
    return {loaded: response.result.loadedExtensions.length, errors: bound.result.errors};
});

await probe("flag_value_storage", async () => {
    const root = workspace("flag-storage");
    const out = path.join(root, "value");
    const {host} = await load("flag-storage", {"flag.ts": `import {appendFileSync} from "node:fs";
export default pi => {
 pi.registerFlag("--test-flag",{description:"stored",type:"boolean",default:false});
 pi.registerCommand("read",{handler:async()=>appendFileSync(${JSON.stringify(out)},JSON.stringify(pi.getFlag("--test-flag")))});
};`});
    await host.request({op: "set_flags", values: [["--test-flag", true]]});
    await commandRun(host, "read");
    host.close();
    assert.deepEqual(readJsonLines(out), [true]);
    return {value: readJsonLines(out)};
});

await probe("provider_post_bind", async () => {
    const out = path.join(workspace("provider-post-out"), "value.jsonl");
    const {host} = await load("provider-post", {
        "provider.ts": `import {appendFileSync} from "node:fs";
const model = {id:"instant-model",name:"Instant",reasoning:false,input:["text"],cost:{input:1,output:2,cacheRead:0.2,cacheWrite:2.5,tiers:[{inputTokensAbove:272000,input:2,output:3,cacheRead:0.2,cacheWrite:2.5}]},contextWindow:128000,maxTokens:4096};
export default pi => pi.registerCommand("provider",{handler:async(_a,ctx)=>{
  pi.registerProvider("instant-provider",{baseUrl:"http://localhost",api:"openai-completions",apiKey:"x",models:[model]});
  const found = ctx.modelRegistry.find("instant-provider","instant-model");
  appendFileSync(${JSON.stringify(out)},JSON.stringify({tiers:found?.cost?.tiers})+"\\n");
  pi.unregisterProvider("instant-provider");
  appendFileSync(${JSON.stringify(out)},JSON.stringify({after:ctx.modelRegistry.find("instant-provider","instant-model")})+"\\n");
}});`,
    });
    await commandRun(host, "provider");
    host.close();
    const seen = readJsonLines(out);
    assert.deepEqual(seen, [
        {tiers: [{inputTokensAbove: 272000, input: 2, output: 3, cacheRead: 0.2, cacheWrite: 2.5}]},
        {},
    ]);
    return {seen};
});

const eventBody = calls => `import {appendFileSync} from "node:fs";
const record = value => appendFileSync(${JSON.stringify(calls)}, value+"\\n");
export default pi => {`;
async function emitAgentEnd(host, count = 1) {
    for (let i = 0; i < count; i++) {
        const response = await lifecycleRun(host, "agent_end", {messages: []}, baseContext());
        assert.equal(response.error, undefined);
    }
}
await probe("event_self_removal", async () => {
    const root = workspace("event-self");
    const calls = path.join(root, "calls");
    const file = extension(root, "self.ts", eventBody(calls) + `
 const unsubscribe = pi.on("agent_end",()=>{record("A");unsubscribe();});
 pi.on("agent_end",()=>record("B"));
};`);
    const host = new Host(root);
    assert.equal((await host.initialize([file])).error, undefined);
    await emitAgentEnd(host, 2);
    host.close();
    assert.deepEqual(readLines(calls), ["A", "B", "B"]);
    return {calls: readLines(calls)};
});
await probe("event_duplicate_removal", async () => {
    const root = workspace("event-duplicate");
    const calls = path.join(root, "calls");
    const file = extension(root, "dupe.ts", eventBody(calls) + `
 const shared=()=>record("shared");
 const stopFirst=pi.on("agent_end",shared);
 const stopB=pi.on("agent_end",()=>record("B"));
 const stopSecond=pi.on("agent_end",shared);
 stopSecond();stopSecond();
 pi.registerCommand("stop-first",{handler:async()=>stopFirst()});
 pi.registerCommand("stop-b",{handler:async()=>stopB()});
};`);
    const host = new Host(root);
    assert.equal((await host.initialize([file])).error, undefined);
    await emitAgentEnd(host);
    await commandRun(host, "stop-first");
    await emitAgentEnd(host);
    await commandRun(host, "stop-b");
    await emitAgentEnd(host);
    const handlers = (await host.request({op: "report_extensions", registrations: true})).result.extensions[0].handlers;
    host.close();
    assert.deepEqual(readLines(calls), ["shared", "B", "B"]);
    assert.deepEqual(handlers, []);
    return {calls: readLines(calls), handlers};
});
await probe("event_removed_pending", async () => {
    const root = workspace("event-pending");
    const calls = path.join(root, "calls");
    const file = extension(root, "pending.ts", eventBody(calls) + `
 let stopB;
 pi.on("agent_end",()=>{record("A");stopB();});
 stopB=pi.on("agent_end",()=>record("B"));
 pi.on("agent_end",()=>record("C"));
};`);
    const host = new Host(root);
    assert.equal((await host.initialize([file])).error, undefined);
    await emitAgentEnd(host, 2);
    host.close();
    assert.deepEqual(readLines(calls), ["A", "B", "C", "A", "C"]);
    return {calls: readLines(calls)};
});
await probe("event_deferred_registration", async () => {
    const root = workspace("event-deferred");
    const calls = path.join(root, "calls");
    const file = extension(root, "deferred.ts", eventBody(calls) + `
 pi.on("agent_end",()=>{record("A");pi.on("agent_end",()=>record("C"));});
 pi.on("agent_end",()=>record("B"));
};`);
    const host = new Host(root);
    assert.equal((await host.initialize([file])).error, undefined);
    await emitAgentEnd(host, 2);
    host.close();
    assert.deepEqual(readLines(calls), ["A", "B", "A", "B", "C"]);
    return {calls: readLines(calls)};
});
await probe("event_nested_dispatch", async () => {
    const root = workspace("event-nested");
    const calls = path.join(root, "calls");
    const file = extension(root, "nested.ts", eventBody(calls) + `
 let stopA, stopB;
 stopA=pi.on("agent_end",async()=>{
   record("A");stopA();stopB();
   pi.on("agent_end",()=>record("C"));
   await new Promise(resolve=>setTimeout(resolve,250));
 });
 stopB=pi.on("agent_end",()=>record("B"));
};`);
    const host = new Host(root);
    assert.equal((await host.initialize([file])).error, undefined);
    const outer = host.send({op: "lifecycle", event: {type: "agent_end", messages: []}, context: baseContext(), data: baseContext()});
    await waitForLines(calls, 1);
    const nested = await host.request({op: "lifecycle", event: {type: "agent_end", messages: []}, context: baseContext(), data: baseContext()});
    assert.equal(nested.error, undefined);
    await outer.promise;
    host.close();
    const seen = readLines(calls);
    assert.deepEqual(seen, ["A", "C", "B"]);
    return {calls: seen};
});

await probe("has_handlers", async () => {
    const {host} = await load("has-handlers", {
        "handler.ts": `export default pi => pi.on("tool_call",async()=>undefined);`,
    });
    const has = type => host.init.events.includes(type);
    const result = {toolCall: has("tool_call"), agentEnd: has("agent_end")};
    host.close();
    assert.deepEqual(result, {toolCall: true, agentEnd: false});
    return result;
});

await probe("provider_headers_mutate", async () => {
    const {host} = await load("headers", {
        "headers.ts": `export default pi => pi.on("before_provider_headers",event=>{event.headers["X-Turn-Index"]="3";});`,
    });
    const response = await lifecycleRun(host, "before_provider_headers", {headers: {"User-Agent": "kimchi/1.0"}}, baseContext());
    host.close();
    assert.equal(response.error, undefined);
    assert.deepEqual(response.result, {"X-Turn-Index": "3", "User-Agent": "kimchi/1.0"});
    return {headers: response.result};
});

await probe("provider_headers_throw", async () => {
    const {host} = await load("headers-throw", {
        "a-throwing.ts": `export default pi => pi.on("before_provider_headers",()=>{throw new Error("header handler boom");});`,
        "b-good.ts": `export default pi => pi.on("before_provider_headers",event=>{event.headers["X-Good"]="yes";});`,
    });
    const response = await lifecycleRun(host, "before_provider_headers", {headers: {"User-Agent": "x"}}, baseContext({mode: "rpc"}));
    host.close();
    const errors = response.updates.filter(update => update.type === "extension_error");
    assert.equal(response.error, undefined);
    assert.deepEqual(response.result, {"X-Good": "yes", "User-Agent": "x"});
    assert.equal(errors.length, 1);
    assert.equal(errors[0].event, "before_provider_headers");
    assert.match(errors[0].error, /header handler boom/);
    return {headers: response.result, errors};
});

for (const root of tempRoots) if (!args.keep) rmSync(root, {recursive: true, force: true});
const failed = Object.entries(observations).filter(([, result]) => !result.ok);
const output = {ok: failed.length === 0, seconds: (performance.now() - started) / 1000, cases: observations};
const body = JSON.stringify(output, null, 2) + "\n";
if (args.out) writeFileSync(args.out, body);
else process.stdout.write(body);
if (failed.length) {
    for (const [name, result] of failed) console.error(name + ":\n" + result.error);
    process.exitCode = 1;
}

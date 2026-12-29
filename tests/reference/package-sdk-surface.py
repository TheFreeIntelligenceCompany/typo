#!/usr/bin/env python3
"""Package/SDK module surface against Pi 1.0.0 and the Rust port.

Usage: python3 tests/reference/package-sdk-surface.py <pi> <rust>

The fixture extension imports every extension-visible package alias/subpath the
Rust host claims to supply, exercises the TypeBox compile/value entry points,
uses the pi-ai compat API registry with an in-process provider stream, reads a
catalog model, and checks the supported TUI/coding-agent helper subset. No
network or credentials are used. The real GitLab Duo custom-provider example is
then loaded with --list-models to verify its runtime imports resolve.
"""
import json, os, re, shutil, subprocess, sys, tempfile
from pathlib import Path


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

PI, RUST = [str(Path(binary).resolve()) for binary in sys.argv[1:3]]
FAIL = []
# Default to the official distribution's examples (next to the Pi binary).
# Override when comparing a source checkout binary: PI_GITLAB_DUO_EXAMPLE=...
EXAMPLE = Path(os.environ.get(
    "PI_GITLAB_DUO_EXAMPLE",
    Path(PI).parent / "examples/extensions/custom-provider-gitlab-duo",
))

EXT = r'''
import * as fs from "node:fs";
import {pathToFileURL} from "node:url";
import path from "node:path";
import {createHash} from "node:crypto";
import { Type } from "typebox";
import * as compile from "typebox/compile";
import * as value from "typebox/value";
import * as sinclair from "@sinclair/typebox";
import * as sinclairCompile from "@sinclair/typebox/compile";
import * as sinclairValue from "@sinclair/typebox/value";
import * as ai from "@earendil-works/pi-ai";
import * as compat from "@earendil-works/pi-ai/compat";
import * as legacyAi from "@mariozechner/pi-ai";
import * as legacyCompat from "@mariozechner/pi-ai/compat";
import * as providersAll from "@earendil-works/pi-ai/providers/all";
import * as legacyProvidersAll from "@mariozechner/pi-ai/providers/all";
import * as tui from "@earendil-works/pi-tui";
import * as legacyTui from "@mariozechner/pi-tui";
import * as coding from "@earendil-works/pi-coding-agent";
import * as legacyCoding from "@mariozechner/pi-coding-agent";
import * as oauth from "@earendil-works/pi-ai/oauth";

const schema = Type.Object({ name: Type.String(), count: Type.Integer() });
const good = { name: "x", count: 1 };
const bad = { name: "x", count: 1.5 };

export default function (pi) {
  pi.registerCommand("surface-check", { description: "Package/SDK surface fixture", handler: async (_args, ctx) => {
    const log = process.env.PI_FIXTURE_LOG;
    const record = (key, data) => fs.appendFileSync(log, JSON.stringify({ key, data }) + "\n");
    const validator = compile.Compile(schema);
    record("typebox", {
      root: Type.String().type,
      compileGood: validator.Check(good),
      compileBad: validator.Check(bad),
      valueGood: value.Value.Check(schema, good),
      valueBad: value.Value.Check(schema, bad),
      namedValueGood: value.Check(schema, good),
      sinclairRoot: sinclair.Type.String().type,
      sinclairCompile: sinclairCompile.Compile(schema).Check(good),
      sinclairValue: sinclairValue.Check(schema, good),
      defaults: [compile.default === compile.Compile, value.default === value.Value],
      codeKeys: Object.keys(compile.Code(schema)).sort(),
      codeType: typeof compile.Code(schema).Code,
      code: compile.Code(schema).Code,
      codeExternal: compile.Code(schema).External,
    });
    record("aliases", {
      aiStringEnum: JSON.stringify(ai.StringEnum(["a", "b"], { description: "d" })),
      compatStringEnum: JSON.stringify(compat.StringEnum(["a", "b"])),
      legacyStringEnum: JSON.stringify(legacyAi.StringEnum(["a", "b"])),
      legacyCompatStringEnum: JSON.stringify(legacyCompat.StringEnum(["a"]))
        === JSON.stringify(compat.StringEnum(["a"])),
      uuid: /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(ai.uuidv7()),
      model: providersAll.getBuiltinModel("anthropic", "claude-haiku-4-5")?.name,
      modelListed: providersAll.getBuiltinModels("anthropic").some(m => m.id === "claude-haiku-4-5"),
      providerListed: providersAll.getBuiltinProviders().includes("anthropic"),
      providers: providersAll.getBuiltinProviders(),
      anthropicModels: providersAll.getBuiltinModels("anthropic").map(m => m.id),
      generatedAt: providersAll.getBuiltinModelDataGeneratedAt(),
      legacyModel: legacyProvidersAll.getBuiltinModel("anthropic", "claude-haiku-4-5")?.name,
      compatGetModel: compat.getModel("anthropic", "claude-haiku-4-5")?.name,
      compatGetModels: compat.getModels("anthropic").some(m => m.id === "claude-haiku-4-5"),
      compatGetProviders: compat.getProviders().includes("anthropic"),
    });

    record("compatCatalog", {
      aliases: [compat.getModel === providersAll.getBuiltinModel,
                compat.getModels === providersAll.getBuiltinModels,
                compat.getProviders === providersAll.getBuiltinProviders],
      staticNames: ["gpt-4.1", "fixture-only"].map(id => compat.getModel("openai", id)?.name ?? null),
      configuredNames: ["gpt-4.1", "fixture-only"].map(id => ctx.modelRegistry.find("openai", id)?.name ?? null),
      listsCustom: compat.getModels("openai").some(model => model.id === "fixture-only"),
    });

    const builtin1 = providersAll.builtinProviders();
    const builtin2 = providersAll.builtinProviders();
    const collection1 = providersAll.builtinModels();
    const collection2 = providersAll.builtinModels();
    const anthropic = builtin1.find(provider => provider.id === "anthropic");
    const radius = builtin1.find(provider => provider.id === "radius");
    const digest = models => createHash("sha256").update(JSON.stringify(models, (_, value) =>
      value && typeof value === "object" && !Array.isArray(value)
        ? Object.fromEntries(Object.keys(value).sort().map(key => [key, value[key]]))
        : value)).digest("hex");
    record("catalogDigests", Object.fromEntries(builtin1.map(({id}) => [id, {
      chat: digest(providersAll.getBuiltinModels(id)),
      image: digest(providersAll.getBuiltinImageModels(id)),
      classifier: digest(providersAll.getBuiltinClassifierModels(id)),
      collection: digest(collection1.getAllModels(id)),
    }])));
    record("builtinCatalog", {
      providerIds: builtin1.map(provider => provider.id),
      providerNames: builtin1.map(provider => provider.name),
      providerCount: builtin1.length,
      providerKeys: Object.keys(anthropic).sort(),
      radiusKeys: Object.keys(radius).sort(),
      baseUrls: builtin1.filter(provider => provider.baseUrl).map(provider => [provider.id, provider.baseUrl]),
      authKeys: builtin1.map(provider => [provider.id, Object.keys(provider.auth).sort()]),
      modelCounts: builtin1.map(provider => [provider.id, provider.getModels().length,
        typeof provider.getAllModels === "function" ? provider.getAllModels().length : null]),
      firstModels: builtin1.map(provider => [provider.id, provider.getModels()[0]?.id ?? null,
        provider.getModels()[0]?.provider ?? null]),
      methodKinds: builtin1.map(provider => [provider.id, typeof provider.filterModels,
        typeof provider.refreshModels, typeof provider.generateImages, typeof provider.classify]),
      providerIdentity: [builtin1 !== builtin2, builtin1[0] !== builtin2[0],
        anthropic.getModels() !== anthropic.getModels(), anthropic.getModels()[0] === anthropic.getModels()[0]],
      collection: {
        keys: Object.keys(collection1).sort(),
        providerIds: collection1.getProviders().map(provider => provider.id),
        providerCount: collection1.getProviders().length,
        modelCount: collection1.getModels().length,
        allModelCount: collection1.getAllModels().length,
        anthropicCount: collection1.getModels("anthropic").length,
        anthropicFirst: collection1.getModel("anthropic", "claude-haiku-4-5")?.name,
        radius: [collection1.getModel("radius", "balanced")?.id, collection1.getModel("radius", "balanced")?.api],
        unknown: [collection1.getProvider("not-builtin"), collection1.getModels("not-builtin"),
          collection1.getModel("not-builtin", "x")],
        identity: [collection1 !== collection2,
          collection1.getProviders()[0] !== collection2.getProviders()[0],
          collection1.getProviders()[0] !== builtin1[0],
          collection1.getModel("anthropic", "claude-haiku-4-5") ===
            builtin1.find(provider => provider.id === "anthropic").getModels()
              .find(model => model.id === "claude-haiku-4-5")],
      },
      getters: {
        providers: providersAll.getBuiltinProviders().map(id => [id,
          providersAll.getBuiltinModels(id).length,
          providersAll.getBuiltinImageModels(id).length,
          providersAll.getBuiltinClassifierModels(id).length]),
        anthropicSame: providersAll.getBuiltinModels("anthropic")[0] ===
          providersAll.getBuiltinModels("anthropic")[0],
        imageProviders: providersAll.getBuiltinProviders()
          .filter(id => providersAll.getBuiltinImageModels(id).length > 0),
        classifierProviders: providersAll.getBuiltinProviders()
          .filter(id => providersAll.getBuiltinClassifierModels(id).length > 0),
        unknown: [providersAll.getBuiltinModels("not-builtin"),
          providersAll.getAllBuiltinModels("not-builtin")],
        radiusExport: typeof providersAll.radiusProvider,
        radiusModels: providersAll.radiusProvider().getModels().length,
      },
      modelObjects: {
        anthropic: providersAll.getBuiltinModel("anthropic", "claude-haiku-4-5"),
        radius: providersAll.getBuiltinModel("radius", "balanced"),
        image: providersAll.getBuiltinImageModel("openrouter", "black-forest-labs/flux.2-flex"),
        classifier: providersAll.getBuiltinClassifierModel("typesafe", "jev-latest"),
      },
    });

    const mutable = providersAll.builtinModels();
    mutable.clearProviders();
    const chat = {id: "legacy", provider: "local"};
    const image = {type: "image", id: "picture", provider: "local"};
    const local = {
      id: "local", name: "Local fixture", getModels: () => [chat],
      getAllModels: () => [chat, image],
      auth: {apiKey: {name: "test", resolve: async () =>
        ({auth: {apiKey: "fixture"}, source: "synthetic"})}},
    };
    mutable.setProvider(local);
    mutable.setProvider({id: "broken", getModels() { throw Error("catalog unavailable"); }});
    const available = await mutable.getAllAvailable("local");
    const view = {
      providers: mutable.getProviders().map(p => p.id),
      sameProvider: mutable.getProvider("local") === local,
      chat: mutable.getModels().map(m => m.id),
      typedChat: mutable.getModelOfType("chat", "local", "legacy") === chat,
      available: available.map(m => m.id),
      image: mutable.getModelOfType("image", "local", "picture") === image,
      auth: await mutable.checkAuth("local"),
      brokenList: mutable.getModels("broken"),
    };
    try { mutable.getProvider("broken").getModels(); }
    catch (error) { view.brokenError = error.message; }
    mutable.setProvider({...local, getAllModels() { throw Error("all models unavailable"); }});
    view.independentReads = [
      mutable.getModels("local").map(m => m.id), mutable.getModel("local", "legacy") === chat,
      (await mutable.getAvailable("local")).map(m => m.id), mutable.getAllModels("local"),
    ];
    mutable.setProvider({...local, getModels: () => []});
    view.replacement = mutable.getModels().length;
    mutable.deleteProvider("local");
    view.deleted = mutable.getProvider("local") === undefined;
    mutable.clearProviders();
    view.remaining = mutable.getProviders().length;
    view.freshCatalog = collection1.getProvider("anthropic") !== undefined;
    record("mutableCatalog", view);

    pi.registerProvider("surface-custom", {api: "openai-completions",
      baseUrl: "http://127.0.0.1:1/v1", apiKey: "fixture", models: [{id: "sm", name: "SM"}]});
    pi.registerVirtualModel({provider: "surface-virtual", id: "svm", name: "SVM",
      route: async () => ({model: {provider: "anthropic", id: "claude-haiku-4-5"}})});
    const afterProviders = providersAll.builtinProviders();
    const afterModels = providersAll.builtinModels();
    record("builtinAfterRegistration", {
      providerIds: afterProviders.map(provider => provider.id),
      providerCount: afterProviders.length,
      modelProviderIds: afterModels.getProviders().map(provider => provider.id),
      modelCount: afterModels.getModels().length,
      allModelCount: afterModels.getAllModels().length,
      customProvider: afterModels.getProvider("surface-custom"),
      customModel: afterModels.getModel("surface-custom", "sm"),
      virtualProvider: afterModels.getProvider("surface-virtual"),
      virtualModel: afterModels.getModel("surface-virtual", "svm"),
      staticCustom: providersAll.getBuiltinModels("surface-custom"),
      staticVirtual: providersAll.getBuiltinModels("surface-virtual"),
      staticProviderIds: providersAll.getBuiltinProviders().filter(id => id.startsWith("surface-")),
      unchanged: JSON.stringify(afterProviders.map(provider => provider.id)) ===
        JSON.stringify(builtin1.map(provider => provider.id)),
    });

    const api = "fixture-compat-api";
    let normalized;
    compat.registerApiProvider({
      api,
      stream(model, context, options) {
        normalized = context.messages.map(m => m.role);
        const message = { role: "assistant", content: [{ type: "text", text: "fixture-ok" }],
          api, provider: model.provider, model: model.id, timestamp: 0, stopReason: "stop",
          usage: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, totalTokens: 0,
            cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 } } };
        const stream = compat.createAssistantMessageEventStream();
        stream.push({ type: "start", partial: message });
        stream.push({ type: "done", reason: "stop", message });
        stream.end();
        return stream;
      },
      streamSimple(model, context, options) {
        normalized = context.messages.map(m => m.role);
        const message = { role: "assistant", content: [{ type: "text", text: "fixture-ok" }],
          api, provider: model.provider, model: model.id, timestamp: 0, stopReason: "stop",
          usage: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, totalTokens: 0,
            cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 } } };
        const stream = compat.createAssistantMessageEventStream();
        stream.push({ type: "start", partial: message });
        stream.push({ type: "done", reason: "stop", message });
        stream.end();
        return stream;
      },
    }, "surface-fixture");
    const registered = compat.getApiProvider(api);
    const plugins = compat.getApiProviders().map(p => p.api).filter(name => name === api);
    const model = { provider: "fixture", id: "fixture-model", api, name: "Fixture", reasoning: false,
      input: ["text"], cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
      contextWindow: 1000, maxTokens: 100 };
    const context = { messages: [
      { role: "system", content: "fixture-system" },
      { role: "user", content: [{ type: "text", text: "fixture-user" }] },
    ] };
    const answer = await compat.completeSimple(model, context, {});
    record("compat", {
      registered: registered?.api,
      count: plugins.length,
      roles: normalized,
      text: answer.content[0]?.text,
      stopReason: answer.stopReason,
      streamFactory: typeof compat.createAssistantMessageEventStream,
      builtinApis: ["anthropicMessagesApi", "openAIResponsesApi", "openAICompletionsApi",
        "googleGenerativeAIApi", "googleVertexApi", "mistralConversationsApi",
        "azureOpenAIResponsesApi", "bedrockConverseStreamApi", "openAICodexResponsesApi",
        "piMessagesApi"].every(name => typeof compat[name] === "function"),
      legacyAliases: typeof compat.streamAnthropic === "function" && typeof compat.streamSimpleAnthropic === "function",
    });
    compat.unregisterApiProviders("surface-fixture");
    record("unregistered", compat.getApiProvider(api) === undefined);

    // Module presence/arguments only: exact TUI cell painting is covered by the
    // terminal fixtures and has pre-existing rendering differences.
    const textLines = new tui.Text("hello").render(10);
    const legacyTextLines = new legacyTui.Text("hello").render(10);
    record("tui", {
      text: [Array.isArray(textLines), textLines.length],
      legacyText: [Array.isArray(legacyTextLines), legacyTextLines.length],
      width: tui.visibleWidth("a界"),
      truncateIsString: typeof tui.truncateToWidth("hello", 3) === "string",
      cursor: tui.CURSOR_MARKER,
      classes: [typeof tui.Container, typeof tui.Box, typeof tui.Spacer, typeof tui.SelectList,
        typeof tui.Editor, typeof tui.Text],
    });
    record("coding", {
      version: coding.VERSION,
      configDir: coding.CONFIG_DIR_NAME,
      agentDir: coding.getAgentDir() === process.env.PI_CODING_AGENT_DIR,
      legacyAgentDir: legacyCoding.getAgentDir() === process.env.PI_CODING_AGENT_DIR,
      theme: typeof coding.Theme,
      border: new coding.DynamicBorder().render(4),
      keyText: typeof coding.keyText("app.exit"),
      hints: [typeof coding.keyHint("app.exit", "exit"), typeof coding.rawKeyHint("ctrl+c", "exit")],
      helpers: [coding.defineTool({name:"x"})?.name, coding.isToolCallEventType("read", {toolName:"read"})],
    });
    const authPath = path.join(coding.getAgentDir(), "auth.json");
    record("storedCredential", {
      defaultPath: coding.readStoredCredential("sdk-fixture"),
      legacyAlias: legacyCoding.readStoredCredential("sdk-fixture", authPath),
      fileUrl: coding.readStoredCredential("sdk-oauth", pathToFileURL(authPath).href),
      homeRelative: coding.readStoredCredential("sdk-env", "~/agent/auth.json"),
      absent: coding.readStoredCredential("other", authPath) === undefined,
      missingFile: coding.readStoredCredential("other", authPath + ".missing") === undefined,
      malformed: coding.readStoredCredential("other", authPath + ".malformed") === undefined,
    });
    record("oauthKeys", Object.keys(oauth).sort());
  }});
}
'''

def env_for(root: Path):
    return dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(root / "agent"),
                PI_FIXTURE_LOG=str(root / "fixture.log"), PI_OFFLINE="1",
                NO_COLOR="1", FORCE_COLOR="0")

def norm(text: str, root: Path):
    return text.replace(str(root), "<ROOT>").replace("pi-port", "pi")

def run(binary, root, args, inp=None):
    p = subprocess.run([binary, *args], cwd=root / "work", env=env_for(root), input=inp,
                       text=True, capture_output=True, timeout=90)
    return p.returncode, norm(p.stdout, root), norm(p.stderr, root)

def scenario(binary):
    root = Path(tempfile.mkdtemp(prefix="sdk-surface-")).resolve()
    try:
        (root / "agent").mkdir(); (root / "work").mkdir()
        configured = {"api": "openai-completions", "apiKey": "fixture", "baseUrl": "http://127.0.0.1:1",
                      "models": [{"id": id, "name": "Fixture override"} for id in ("gpt-4.1", "fixture-only")]}
        (root / "agent" / "models.json").write_text(json.dumps({"providers": {"openai": configured}}))
        (root / "agent" / "auth.json").write_text("\ufeff" + json.dumps({
            "sdk-fixture": {"type": "api_key", "key": "!echo fixture"},
            "sdk-env": {"type": "api_key", "key": "$FIXTURE_KEY", "env": {"FIXTURE_KEY": "unused"}},
            "sdk-oauth": {"type": "oauth", "access": "fake", "expires": 123},
        }), encoding="utf-8")
        (root / "agent" / "auth.json.malformed").write_text("{")
        (root / "surface.ts").write_text(EXT)
        out = {}
        code, stdout, stderr = run(binary, root, ["--mode", "rpc", "--offline", "--no-session", "-e", str(root / "surface.ts")],
            '{"type":"get_commands","id":"c1"}\n{"type":"prompt","id":"p1","message":"/surface-check"}\n')
        records = {}
        log = root / "fixture.log"
        if log.exists():
            for line in log.read_text().splitlines():
                item = json.loads(line)
                records[item["key"]] = item["data"]
        out["records"] = records
        out["rpc"] = {"code": code, "commands": "surface-check" in stdout, "error": stderr.strip()}

        if EXAMPLE.exists():
            code, stdout, stderr = run(binary, root, ["--offline", "--list-models", "-e", str(EXAMPLE)])
            out["gitlabExample"] = {
                "code": code,
                "noModels": "No models available" in stdout,
                "error": "" if code == 0 and "Failed to load extension" not in stderr else stderr.strip()[:400],
            }
        return out
    finally:
        shutil.rmtree(root, ignore_errors=True)

def main():
    results = {}
    for label, binary in [("pi", PI), ("rust", RUST)]:
        results[label] = scenario(binary)
        stored = {"type": "api_key", "key": "!echo fixture"}
        if results[label]["records"].get("storedCredential") != {
            "defaultPath": stored, "legacyAlias": stored,
            "fileUrl": {"type": "oauth", "access": "fake", "expires": 123},
            "homeRelative": {"type": "api_key", "key": "$FIXTURE_KEY", "env": {"FIXTURE_KEY": "unused"}},
            "absent": True, "missingFile": True, "malformed": True,
        }:
            FAIL.append(f"{label} storedCredential")
        expected = {
            "providers": ["local", "broken"], "sameProvider": True,
            "chat": ["legacy"], "typedChat": True, "available": ["legacy", "picture"],
            "image": True, "auth": {"source": "synthetic", "type": "api_key"},
            "brokenList": [], "brokenError": "catalog unavailable",
            "independentReads": [["legacy"], True, ["legacy"], []],
            "replacement": 0, "deleted": True, "remaining": 0, "freshCatalog": True,
        }
        catalog = {"aliases": [True, True, True], "staticNames": ["GPT-4.1", None],
                   "configuredNames": ["Fixture override", "Fixture override"], "listsCustom": False}
        if results[label]["records"].get("compatCatalog") != catalog:
            FAIL.append(f"{label} compatCatalog")
        if results[label]["records"].get("mutableCatalog") != expected:
            FAIL.append(f"{label} mutableCatalog")
        print(f"--- {label} ---")
        print(json.dumps(results[label], indent=1, sort_keys=True)[:8000])
    for key in sorted(set(results["pi"]) | set(results["rust"])):
        if results["pi"].get(key) != results["rust"].get(key):
            FAIL.append(key)
            print(f"MISMATCH {key}:\n  pi  ={results['pi'].get(key)!r}\n  rust={results['rust'].get(key)!r}")
    print("RESULT:", "FAIL " + ",".join(FAIL) if FAIL else "PASS")
    sys.exit(1 if FAIL else 0)

if __name__ == "__main__":
    main()

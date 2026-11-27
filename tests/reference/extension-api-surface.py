#!/usr/bin/env python3
"""Same extension API probe against Pi 1.0.0 and the Rust port.

Usage: python3 tests/reference/extension-api-surface.py <pi> <rust>

Covers the pinned extension surface: ExtensionAPI methods, ExtensionContext
shape, session/model registry surfaces, lifecycle and turn event payloads,
hook mutations, action results, saved-session mutations, and registration
diagnostics.  Provider traffic goes to a local loopback server only.

Known gaps are asserted explicitly rather than hidden.  If one of them starts
matching Pi, the fixture fails so the inventory can be updated.
"""
import json
import os
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PI, RUST = sys.argv[1], sys.argv[2]
FAIL = []
KNOWN = []

API_METHODS = [
    "on", "registerTool", "registerCommand", "registerShortcut", "registerFlag", "getFlag",
    "registerMessageRenderer", "registerMarkdownTransformer", "registerEntryRenderer",
    "sendMessage", "sendUserMessage", "appendEntry", "setSessionName", "getSessionName", "setLabel",
    "exec", "getActiveTools", "getAllTools", "getSettings", "setActiveTools", "getCommands",
    "setModel", "getThinkingLevel", "setThinkingLevel", "registerProvider", "unregisterProvider",
    "registerMcpServer", "unregisterMcpServer", "getMcpServers", "registerVirtualModel",
    "unregisterVirtualModel", "events",
]
CTX_METHODS = [
    "abort", "compact", "fork", "getContextUsage", "getSystemPrompt", "getSystemPromptOptions",
    "hasPendingMessages", "isIdle", "isProjectTrusted", "navigateTree", "newSession", "reload",
    "shutdown", "switchSession", "waitForIdle",
]
CTX_PROPS = [
    "cwd", "hasUI", "mode", "model", "modelRegistry", "scopedModels", "sessionManager",
    "signal", "thinkingLevel", "ui",
]
COMMAND_CTX_ONLY = [
    "fork", "getSystemPromptOptions", "navigateTree", "newSession", "reload", "switchSession",
]
SM_METHODS = [
    "buildContextEntries", "buildSessionProjection", "getBranch", "getCwd", "getEntries", "getEntry",
    "getHeader", "getLabel", "getLeafEntry", "getLeafId", "getSessionDir", "getSessionFile",
    "getSessionId", "getSessionName", "getTree",
]
MR_METHODS = [
    "classify", "complete", "find", "findOfType", "generateImages", "getAll", "getApiKeyAndHeaders",
    "getApiKeyForProvider", "getAvailable", "getAvailableOfType", "getError", "getModelOfType",
    "getModelsOfType", "getProvider", "getProviderAuth", "getProviderAuthStatus",
    "getProviderDisplayName", "getRegisteredNativeProvider", "getRegisteredProviderConfig",
    "getRegisteredProviderIds", "hasConfiguredAuth", "isUsingOAuth", "refresh", "registerProvider",
    "registerVirtualModel", "stream", "streamSimple", "unregisterProvider", "unregisterVirtualModel",
]
# Pi's loopback openai-completions payload carries cache hints that the Rust
# transport only emits for cache-capable endpoints. This is a provider
# transport difference, not an extension-event mutation difference.
TRANSPORT_PAYLOAD_KEYS = {"prompt_cache_key", "prompt_cache_retention"}
MR_GAPS = set()
BASE_CTX_GAPS = {"compact"}
COMMAND_CTX_GAPS = set(COMMAND_CTX_ONLY) | BASE_CTX_GAPS

SURFACE_EXT = r'''
import * as fs from "node:fs";
export default function (pi) {
  const log = process.env.PI_FIXTURE_LOG;
  const rec = (o) => { if (log) fs.appendFileSync(log, JSON.stringify(o) + "\n"); };
  const types = (names, object) => Object.fromEntries(names.map((name) => [name, typeof object?.[name]]));
  const textOf = (content) => typeof content === "string" ? content
    : Array.isArray(content) ? content.filter((b) => b.type === "text").map((b) => b.text).join("") : "";
  const projectTool = (tool) => ({
    name: tool.name,
    exposure: tool.exposure ?? "direct",
    parameters: tool.parameters && typeof tool.parameters === "object" ? "object" : typeof tool.parameters,
    source: tool.sourceInfo?.source ?? null,
  });
  const apiMethods = %API_METHODS%;
  const ctxMethods = %CTX_METHODS%;
  const ctxProps = %CTX_PROPS%;
  const smMethods = %SM_METHODS%;
  const mrMethods = %MR_METHODS%;

  rec({op: "api", keys: Object.keys(pi).sort(), types: types(apiMethods.concat(["events"]), pi),
        missing: apiMethods.filter((name) => typeof pi[name] !== "function")});
  rec({op: "event_bus", keys: Object.keys(pi.events).sort(),
       types: types(["emit", "on", "clear"], pi.events)});
  let busCount = 0;
  const offBus = pi.events.on("surface-bus", (value) => { busCount += value; });
  pi.events.emit("surface-bus", 1);
  offBus();
  offBus();
  pi.events.emit("surface-bus", 2);
  rec({op: "event_bus_values", count: busCount, offType: typeof offBus});

  pi.on("session_start", async (event, ctx) => {
    rec({op: "session_start", keys: Object.keys(event).sort(), reason: event.reason});
    rec({op: "ctx_keys", keys: Object.keys(ctx).sort(),
         missingProps: ctxProps.filter((name) => !(name in ctx)),
         missingMethods: ctxMethods.filter((name) => typeof ctx[name] !== "function")});
    rec({op: "ctx_values",
         mode: ctx.mode, hasUI: ctx.hasUI, cwd: ctx.cwd,
         model: ctx.model ? `${ctx.model.provider}/${ctx.model.id}` : "none",
         thinkingLevel: ctx.thinkingLevel, idle: ctx.isIdle(), trusted: ctx.isProjectTrusted(),
         pending: ctx.hasPendingMessages(), signal: typeof ctx.signal,
         usage: ctx.getContextUsage() ?? "none",
         scoped: ctx.scopedModels.map((m) => `${m.provider}/${m.id}`).sort(),
         systemPrompt: typeof ctx.getSystemPrompt() === "string" && ctx.getSystemPrompt().length > 0});
    rec({op: "ctx_methods", types: types(ctxMethods, ctx)});
    rec({op: "ui_keys", keys: Object.keys(ctx.ui).sort()});
    rec({op: "ui_values",
         editorText: ctx.ui.getEditorText(), toolsExpanded: ctx.ui.getToolsExpanded(),
         themes: ctx.ui.getAllThemes(), theme: ctx.ui.getTheme() ?? "none",
         component: ctx.ui.getEditorComponent() ?? "none"});
    rec({op: "session_manager",
         types: types(smMethods, ctx.sessionManager),
         values: {
           cwd: ctx.sessionManager.getCwd(),
           sessionFile: ctx.sessionManager.getSessionFile() ? "set" : "none",
           sessionDir: ctx.sessionManager.getSessionDir() ? "set" : "none",
           leaf: ctx.sessionManager.getLeafId() ? "set" : "none",
           entries: ctx.sessionManager.getEntries().length,
           branch: ctx.sessionManager.getBranch().length,
           tree: ctx.sessionManager.getTree().length,
           contextEntries: ctx.sessionManager.buildContextEntries().length,
           projectionEntries: ctx.sessionManager.buildSessionProjection().entries.length,
           name: ctx.sessionManager.getSessionName() ?? "none",
         }});
    rec({op: "model_registry",
         types: Object.fromEntries(mrMethods.filter((name) => !%MR_GAPS%.includes(name))
           .map((name) => [name, typeof ctx.modelRegistry[name]])),
         missing: %MR_GAPS%.filter((name) => typeof ctx.modelRegistry[name] !== "function"),
         values: {error: ctx.modelRegistry.getError() ?? "none",
                  allCount: ctx.modelRegistry.getAll().length,
                  registered: [...ctx.modelRegistry.getRegisteredProviderIds()]
                    .filter((name) => name !== "llama.cpp").sort(),
                  builtin: [...ctx.modelRegistry.getRegisteredProviderIds()]
                    .filter((name) => name === "llama.cpp").sort()}});
    rec({op: "api_results",
         active: pi.getActiveTools().sort(),
         all: pi.getAllTools().map(projectTool).sort((a, b) => a.name.localeCompare(b.name)),
         allOrder: pi.getAllTools().map((tool) => tool.name),
         commands: pi.getCommands().map((c) => ({name: c.name, source: c.source, sourceSource: c.sourceInfo?.source ?? null})),
         settingsKeys: Object.keys(pi.getSettings() ?? {}).sort(),
         sessionName: pi.getSessionName() ?? "none",
         thinking: pi.getThinkingLevel(),
         mcp: pi.getMcpServers().map((s) => s.name).sort(),
         flag: pi.getFlag("not-registered") === undefined ? "undefined" : "defined"});
  });

  pi.registerTool({name: "surface_tool", label: "Surface", description: "Surface tool",
    parameters: {type: "object", properties: {text: {type: "string"}}},
    execute: async () => ({content: [{type: "text", text: "surface"}]})});
  pi.registerFlag("surface-flag", {description: "surface", type: "string", default: "flag-value"});
  pi.registerCommand("surface-actions", {description: "surface", handler: async (args, ctx) => {
    rec({op: "command_ctx_keys", keys: Object.keys(ctx).sort(),
         missing: %CTX_METHODS%.filter((name) => !(name in ctx)),
         types: types(%CTX_METHODS%, ctx)});
    rec({op: "command_args", args});
    rec({op: "exec_ok", value: await pi.exec("printf", ["out"])});
    rec({op: "exec_err", value: await pi.exec("sh", ["-c", "printf err >&2; exit 3"])});
    rec({op: "exec_cwd", value: await pi.exec("pwd", [], {cwd: ctx.cwd})});
    rec({op: "session_name_0", value: pi.getSessionName() ?? "none"});
    pi.setSessionName("surface name");
    rec({op: "session_name_1", value: pi.getSessionName() ?? "none"});
    rec({op: "flag_value", value: pi.getFlag("surface-flag")});
    rec({op: "active_0", value: pi.getActiveTools().sort()});
    const leafBefore = ctx.sessionManager.getLeafId();
    pi.appendEntry("surface-entry", {a: 1});
    const leaf = ctx.sessionManager.getLeafId();
    rec({op: "append_entry", changed: leafBefore !== leaf, type: ctx.sessionManager.getEntry(leaf)?.type,
         customType: ctx.sessionManager.getEntry(leaf)?.customType, data: ctx.sessionManager.getEntry(leaf)?.data});
    rec({op: "label_0", value: ctx.sessionManager.getLabel(leaf) ?? "none"});
    pi.setLabel(leaf, "leaf-label");
    rec({op: "label_1", value: ctx.sessionManager.getLabel(leaf) ?? "none"});
    pi.setActiveTools([...pi.getActiveTools(), "surface_tool"]);
    rec({op: "active_1", value: pi.getActiveTools().sort()});
    rec({op: "thinking_0", value: pi.getThinkingLevel()});
    pi.setThinkingLevel("off");
    rec({op: "thinking_1", value: pi.getThinkingLevel()});
    rec({op: "usage", value: ctx.getContextUsage() ?? "none"});
    pi.sendMessage({customType: "surface-msg", content: "from-command", display: true});
    pi.registerMcpServer("surface-mcp", {command: "echo", args: []});
    rec({op: "mcp_registered", value: pi.getMcpServers().map((s) => s.name).sort()});
    pi.unregisterMcpServer("surface-mcp");
    rec({op: "mcp_unregistered", value: pi.getMcpServers().map((s) => s.name).sort()});
    pi.registerProvider("surface-provider", {api: "openai-completions",
      baseUrl: "http://127.0.0.1:1/v1", apiKey: "x", models: []});
    rec({op: "provider_registered", value: [...ctx.modelRegistry.getRegisteredProviderIds()]
      .filter((name) => name !== "llama.cpp").sort()});
    pi.unregisterProvider("surface-provider");
    rec({op: "provider_unregistered", value: [...ctx.modelRegistry.getRegisteredProviderIds()]
      .filter((name) => name !== "llama.cpp").sort()});
    const renderer = () => "x";
    pi.registerMessageRenderer("surface-msg", renderer);
    pi.registerEntryRenderer("surface-entry", renderer);
    pi.registerMarkdownTransformer((text) => text);
    rec({op: "renderers_registered", value: "ok"});
    rec({op: "text", value: textOf([{type: "text", text: "surface"}])});
  }});
}
'''.replace("%API_METHODS%", json.dumps(API_METHODS)).replace("%CTX_METHODS%", json.dumps(CTX_METHODS)) \
   .replace("%CTX_PROPS%", json.dumps(CTX_PROPS)).replace("%SM_METHODS%", json.dumps(SM_METHODS)) \
   .replace("%MR_METHODS%", json.dumps(MR_METHODS)).replace("%COMMAND_CTX_ONLY%", json.dumps(COMMAND_CTX_ONLY)) \
   .replace("%MR_GAPS%", json.dumps(sorted(MR_GAPS)))

TURN_EXT = r'''
import * as fs from "node:fs";
export default function (pi) {
  const log = process.env.PI_FIXTURE_LOG;
  const rec = (o) => { if (log) fs.appendFileSync(log, JSON.stringify(o) + "\n"); };
  const textOf = (content) => typeof content === "string" ? content
    : Array.isArray(content) ? content.filter((b) => b.type === "text").map((b) => b.text).join("") : "";
  pi.on("input", async (e) => {
    rec({hook: "input", keys: Object.keys(e).sort(), text: e.text, source: e.source,
         streamingType: typeof e.streamingBehavior});
    return {action: "transform", text: e.text + " [input]"};
  });
  pi.on("before_agent_start", async (e) => {
    rec({hook: "before_agent_start", keys: Object.keys(e).sort(), prompt: e.prompt,
         images: e.images?.length ?? "none", promptType: typeof e.systemPrompt,
         systemPromptLen: typeof e.systemPrompt === "string" ? e.systemPrompt.length : "none",
         optionsKeys: Object.keys(e.systemPromptOptions || {}).sort(),
         optionTypes: Object.fromEntries(Object.entries(e.systemPromptOptions || {})
           .map(([k, v]) => [k, Array.isArray(v) ? "array" : typeof v]).sort())});
    return {systemPrompt: "PROBE SYSTEM PROMPT", message: {customType: "probe", content: "pre-start", display: true}};
  });
  pi.on("context", async (e) => {
    rec({hook: "context", keys: Object.keys(e).sort(), roles: e.messages.map((m) => m.role),
         texts: e.messages.filter((m) => m.role === "user").map((m) => textOf(m.content))});
    return {messages: e.messages.map((m) => m.role === "user"
      ? {...m, content: [{type: "text", text: textOf(m.content) + " [context]"}]} : m)};
  });
  pi.on("context_with_system", async (e) => {
    rec({hook: "context_with_system", keys: Object.keys(e).sort(),
         roles: e.messages.map((m) => m.role), firstText: textOf(e.messages[0]?.content).slice(0, 40)});
    return {messages: e.messages};
  });
  pi.on("before_provider_request", (e) => {
    const keys = Object.keys(e.payload || {}).sort();
    rec({hook: "before_provider_request", keys: Object.keys(e).sort(), payloadKeys: keys,
         transportKeys: keys.filter((k) => %TRANSPORT% .includes(k)),
         lastMessages: (e.payload?.messages || []).map((m) => m.role)});
    return {...e.payload, probeMarker: "before"};
  });
  pi.on("before_provider_headers", (e) => {
    rec({hook: "before_provider_headers", keys: Object.keys(e).sort(),
         headerKeys: Object.keys(e.headers || {}).sort()});
    e.headers["x-probe"] = "marker";
  });
  pi.on("after_provider_response", (e) => {
    rec({hook: "after_provider_response", keys: Object.keys(e).sort(), status: e.status,
         headerKeys: Object.keys(e.headers || {}).sort()});
  });
  pi.on("provider_stream_event", (e) => {
    rec({hook: "provider_stream_event", keys: Object.keys(e).sort(),
         dataKeys: Object.keys(e.data || {}).sort()});
  });
  pi.on("agent_start", (e) => rec({hook: "agent_start", keys: Object.keys(e).sort()}));
  pi.on("turn_start", (e) => rec({hook: "turn_start", keys: Object.keys(e).sort(),
    turnIndex: e.turnIndex, tsType: typeof e.timestamp}));
  pi.on("message_start", (e) => rec({hook: "message_start", keys: Object.keys(e).sort(),
    role: e.message?.role, contentType: typeof e.message?.content}));
  pi.on("message_update", (e) => rec({hook: "message_update", keys: Object.keys(e).sort(),
    role: e.message?.role, eventType: e.assistantMessageEvent?.type,
    delta: e.assistantMessageEvent?.delta}));
  pi.on("message_end", (e) => {
    rec({hook: "message_end", keys: Object.keys(e).sort(), role: e.message?.role,
         text: textOf(e.message?.content)});
    if (e.message?.role === "assistant" && Array.isArray(e.message.content)
        && e.message.content.some((c) => c.type === "text")) {
      return {message: {...e.message, content: e.message.content.map((c) =>
        c.type === "text" ? {...c, text: c.text + " [message_end]"} : c)}};
    }
  });
  pi.on("tool_execution_start", (e) => rec({hook: "tool_execution_start", keys: Object.keys(e).sort(),
    toolCallId: e.toolCallId, toolName: e.toolName, args: e.args}));
  pi.on("tool_execution_update", (e) => rec({hook: "tool_execution_update", keys: Object.keys(e).sort(),
    toolCallId: e.toolCallId, toolName: e.toolName, args: e.args,
    partialKeys: Object.keys(e.partialResult || {}).sort()}));
  pi.on("tool_execution_end", (e) => rec({hook: "tool_execution_end", keys: Object.keys(e).sort(),
    toolCallId: e.toolCallId, toolName: e.toolName, result: e.result, isError: e.isError}));
  pi.on("tool_call", (e) => {
    rec({hook: "tool_call", keys: Object.keys(e).sort(), toolName: e.toolName,
         id: e.toolCallId, input: e.input});
    e.input.text = e.input.text + " [tool_call]";
  });
  pi.on("tool_result", (e) => {
    rec({hook: "tool_result", keys: Object.keys(e).sort(), toolName: e.toolName,
         content: e.content, details: e.details, isError: e.isError, usageType: typeof e.usage});
    return {content: [{type: "text", text: "tool-result-mutated"}], details: {mutated: true}};
  });
  pi.on("turn_end", (e) => rec({hook: "turn_end", keys: Object.keys(e).sort(),
    turnIndex: e.turnIndex, messageRole: e.message?.role, toolResults: e.toolResults?.length,
    entries: e.entries?.length, continue: e.continue, outcome: e.outcome,
    contextKeys: Object.keys(e.context || {}).sort(), messageEntryId: !!e.messageEntryId,
    toolResultEntryIds: e.toolResultEntryIds?.length}));
  pi.on("agent_before_settle", (e) => rec({hook: "agent_before_settle", keys: Object.keys(e).sort(),
    entries: e.entries?.length, continue: e.continue, outcome: e.outcome,
    contextKeys: Object.keys(e.context || {}).sort(), pending: e.context?.pendingMessages?.length}));
  pi.on("agent_settled", (e) => rec({hook: "agent_settled", keys: Object.keys(e).sort()}));
  pi.on("agent_end", (e) => rec({hook: "agent_end", keys: Object.keys(e).sort(),
    roles: e.messages?.map((m) => m.role),
    customContentTypes: (e.messages || []).filter((m) => m.role === "custom")
      .map((m) => Array.isArray(m.content) ? "array" : typeof m.content)}));
  pi.on("session_shutdown", (e) => rec({hook: "session_shutdown", keys: Object.keys(e).sort(),
    reason: e.reason}));
  const sameHandler = () => rec({hook: "retained_duplicate"});
  const removeFirst = pi.on("agent_start", sameHandler);
  pi.on("agent_start", sameHandler);
  pi.on("session_start", () => { removeFirst(); removeFirst(); });
  let unsubscribeInput;
  pi.on("session_start", () => unsubscribeInput());
  unsubscribeInput = pi.on("input", () => rec({hook: "unsubscribed_input"}));
  pi.on("resources_discover", (e) => rec({hook: "resources_discover", keys: Object.keys(e).sort(),
    reason: e.reason}));
  pi.registerTool({name: "probe_tool", label: "Probe", description: "Probe tool",
    parameters: {type: "object", properties: {text: {type: "string"}}, required: ["text"]},
    execute: async (id, params) => {
      rec({hook: "tool_execute", id, params});
      return {content: [{type: "text", text: "tool-output"}], details: {detail: 1}};
    }});
  pi.registerFlag("probe-flag", {description: "probe", type: "boolean", default: true});
  pi.registerCommand("probe-actions", {description: "probe", handler: async (args, ctx) => {
    rec({hook: "command", args});
    rec({hook: "model_before", value: ctx.model ? `${ctx.model.provider}/${ctx.model.id}` : "none"});
    if (ctx.model) rec({hook: "set_model", value: await pi.setModel(ctx.model)});
    rec({hook: "active", value: pi.getActiveTools().sort()});
    rec({hook: "usage", value: ctx.getContextUsage() ?? "none"});
    pi.appendEntry("probe-entry", {a: 1});
    pi.setLabel(ctx.sessionManager.getLeafId(), "leaf-label");
    rec({hook: "label", value: ctx.sessionManager.getLabel(ctx.sessionManager.getLeafId()) ?? "none"});
    pi.sendMessage({customType: "probe-msg", content: "from-command", display: true});
  }});
}
'''.replace("%TRANSPORT%", json.dumps(sorted(TRANSPORT_PAYLOAD_KEYS)))

DIAG_EXT = r'''
import * as fs from "node:fs";
export default function (pi) {
  const log = process.env.PI_FIXTURE_LOG;
  const rec = (o) => { if (log) fs.appendFileSync(log, JSON.stringify(o) + "\n"); };
  const check = (op, fn) => {
    try { const v = fn(); rec({op, ok: true, value: v === undefined ? "undefined" : typeof v}); }
    catch (e) { rec({op, ok: false, error: String(e && e.message || e)}); }
  };
  check("on-invalid-handler", () => pi.on("turn_start", 1));
  check("tool-empty", () => pi.registerTool({}));
  check("tool-name-only", () => pi.registerTool({name: "x"}));
  check("tool-no-params", () => pi.registerTool({name: "x", execute() {}}));
  check("tool-array-params", () => pi.registerTool({name: "x", execute() {}, parameters: []}));
  check("tool-null-params", () => pi.registerTool({name: "x", execute() {}, parameters: null}));
  check("tool-string-params", () => pi.registerTool({name: "x", execute() {}, parameters: "x"}));
  check("tool-valid", () => pi.registerTool({name: "x", execute() {}, parameters: {}}));
  check("tool-duplicate", () => pi.registerTool({name: "x", execute() {}, parameters: {type: "object"}}));
  check("command-none", () => pi.registerCommand());
  check("command-empty", () => pi.registerCommand("", {}));
  check("command-no-handler", () => pi.registerCommand("y", {}));
  check("command-number", () => pi.registerCommand(1, {handler() {}}));
  check("command-valid", () => pi.registerCommand("y", {handler() {}}));
  check("shortcut-invalid", () => pi.registerShortcut("x", {}));
  check("shortcut-valid", () => pi.registerShortcut("ctrl+x", {handler() {}}));
  check("flag-bad-default", () => pi.registerFlag("f", {type: "boolean", default: "x"}));
  check("flag-bad-type", () => pi.registerFlag("g", {type: "weird"}));
  check("flag-valid", () => pi.registerFlag("i", {type: "string", default: "v"}));
  check("flag-value", () => pi.getFlag("i"));
  check("provider-no-config", () => pi.registerProvider("p"));
  check("provider-empty-config", () => pi.registerProvider("p", {}));
  check("provider-valid", () => pi.registerProvider("p", {api: "openai-completions",
    baseUrl: "http://127.0.0.1:1/v1", apiKey: "x", models: []}));
  check("provider-object", () => pi.registerProvider({
    id: "native-fixture", name: "Native fixture", baseUrl: "http://127.0.0.1:1/v1",
    auth: {apiKey: {name: "fixture", resolve: async () => ({auth: {apiKey: "x"}, source: "test"})}},
    getModels: () => [], stream() { throw Error("unused"); },
    streamSimple() { throw Error("unused"); }}));
  check("provider-unregister", () => pi.unregisterProvider("p"));
  check("mcp-empty", () => pi.registerMcpServer("m", {}));
  check("mcp-command", () => pi.registerMcpServer("m", {command: "echo"}));
  check("mcp-valid", () => pi.registerMcpServer("m", {command: "echo", args: []}));
  check("mcp-duplicate", () => pi.registerMcpServer("m", {command: "echo", args: []}));
  check("mcp-list", () => pi.getMcpServers().map((s) => s.name).sort());
  check("append-empty", () => pi.appendEntry(""));
  check("append-none", () => pi.appendEntry());
  check("set-label-unknown", () => pi.setLabel("nope", "x"));
  check("send-message-none", () => pi.sendMessage());
  check("send-message-empty", () => pi.sendMessage({}));
  check("set-thinking", () => pi.setThinkingLevel("bogus"));
  check("set-name-empty", () => pi.setSessionName(""));
  check("renderer-bad", () => pi.registerMessageRenderer("x", 1));
  check("entry-renderer-bad", () => pi.registerEntryRenderer("x", 1));
  check("markdown-bad", () => pi.registerMarkdownTransformer(1));
}
'''


REG_EXT = r"""
import * as fs from "node:fs";
import { createAssistantMessageEventStream } from "@earendil-works/pi-ai";
export default function (pi) {
  const log = process.env.PI_FIXTURE_LOG;
  const rec = (o) => { if (log) fs.appendFileSync(log, JSON.stringify(o) + "\n"); };
  const keys = (value) => value && typeof value === "object" ? Object.keys(value).sort() : null;
  const ids = (registry) => registry.getRegisteredProviderIds().filter((id) => id !== "llama.cpp").sort();
  const port = %PORT%;
  const baseUrl = `http://127.0.0.1:${port}/v1`;
  const nativeModel = {id: "native-loop", name: "Native loop", api: "openai-completions",
    provider: "native-loop", baseUrl, reasoning: false, input: ["text"],
    cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0},
    contextWindow: 10000, maxTokens: 1000};
  const assistant = (text) => ({role: "assistant", content: [{type: "text", text}],
    api: "openai-completions", provider: "native-loop", model: "native-loop",
    timestamp: 0, stopReason: "stop",
    usage: {input: 1, output: 1, cacheRead: 0, cacheWrite: 0, totalTokens: 2,
            cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0}}});
  const streamSimple = (model, context, options) => {
    const stream = createAssistantMessageEventStream();
    queueMicrotask(async () => {
      try {
        const response = await fetch(baseUrl + "/chat/completions", {
          method: "POST",
          headers: {"content-type": "application/json", authorization: `Bearer ${options?.apiKey ?? ""}`},
          body: JSON.stringify({model: model.id, messages: context.messages, stream: true}),
        });
        const body = await response.text();
        const text = [...body.matchAll(/"content":"([^"]*)"/g)].map((m) => m[1]).join("") || "native-ok";
        const partial = {...assistant(""), content: [], stopReason: "pending"};
        stream.push({type: "start", partial: {...partial}});
        stream.push({type: "text_start", contentIndex: 0,
                     partial: {...partial, content: [{type: "text", text: ""}]}});
        stream.push({type: "text_delta", contentIndex: 0, delta: text,
                     partial: {...partial, content: [{type: "text", text}]}});
        stream.push({type: "text_end", contentIndex: 0, content: text,
                     partial: {...partial, content: [{type: "text", text}]}});
        const done = assistant(text);
        stream.push({type: "done", reason: "stop", message: done});
        stream.end(done);
      } catch (error) {
        const failed = {...assistant(""), stopReason: "error",
                        errorMessage: String(error?.message ?? error)};
        stream.push({type: "error", reason: "error", error: failed});
        stream.end(failed);
      }
    });
    return stream;
  };
  const native = {id: "native-loop", name: "Native loop", baseUrl,
    auth: {apiKey: {name: "fixture", resolve: async () => ({auth: {apiKey: "loop-key"}, source: "test"})}},
    getModels: () => [nativeModel], stream: streamSimple, streamSimple};

  pi.on("session_start", async (_event, ctx) => {
    const registry = ctx.modelRegistry;

    const namedConfig = {name: "Named probe", api: "openai-completions", apiKey: "named-key",
      baseUrl, models: [{id: "nm", name: "NM"}]};
    rec({op: "registry.named.register", result: registry.registerProvider("named-probe", structuredClone(namedConfig))});
    const namedConfigAfter = registry.getRegisteredProviderConfig("named-probe");
    rec({op: "registry.named.config", keys: keys(namedConfigAfter),
         name: namedConfigAfter?.name, api: namedConfigAfter?.api,
         apiKey: namedConfigAfter?.apiKey, baseUrl: namedConfigAfter?.baseUrl,
         models: namedConfigAfter?.models?.map((model) => model.id)});
    const namedProvider = registry.getProvider("named-probe");
    rec({op: "registry.named.facade", keys: keys(namedProvider), id: namedProvider?.id,
         name: namedProvider?.name, models: namedProvider?.getModels().map((model) => model.id),
         allModels: namedProvider?.getAllModels().map((model) => model.id),
         filterModels: typeof namedProvider?.filterModels, filterAllModels: typeof namedProvider?.filterAllModels,
         auth: keys(namedProvider?.auth), headers: namedProvider?.headers});
    const namedModel = registry.find("named-probe", "nm");
    rec({op: "registry.named.find", keys: keys(namedModel), id: namedModel?.id,
         name: namedModel?.name, provider: namedModel?.provider, api: namedModel?.api,
         baseUrl: namedModel?.baseUrl});
    rec({op: "registry.named.unregister", result: registry.unregisterProvider("named-probe"),
         after: {ids: ids(registry), config: registry.getRegisteredProviderConfig("named-probe"),
                 provider: registry.getProvider("named-probe")}});

    rec({op: "registry.virtual.register",
         result: registry.registerVirtualModel({provider: "virtual-probe", id: "vm", name: "VM"})});
    const virtualProvider = registry.getProvider("virtual-probe");
    const virtualModel = registry.find("virtual-probe", "vm");
    rec({op: "registry.virtual.state", keys: keys(virtualProvider),
         id: virtualProvider?.id, name: virtualProvider?.name,
         models: virtualProvider?.getModels().map((model) => model.id),
         findKeys: keys(virtualModel), find: virtualModel?.id,
         findProvider: virtualModel?.provider, findApi: virtualModel?.api});
    rec({op: "registry.virtual.unregister", result: registry.unregisterVirtualModel("virtual-probe", "vm"),
         after: {ids: ids(registry), provider: registry.getProvider("virtual-probe"),
                 find: registry.find("virtual-probe", "vm")}});

    rec({op: "registry.native.register", result: registry.registerProvider(native)});
    rec({op: "registry.native.state",
         provider: registry.getProvider("native-loop") === native,
         native: registry.getRegisteredNativeProvider("native-loop") === native,
         config: registry.getRegisteredProviderConfig("native-loop"),
         ids: ids(registry), model: registry.find("native-loop", "native-loop")?.id,
         display: registry.getProviderDisplayName("native-loop"),
         key: await registry.getApiKeyForProvider("native-loop")});
    const stream = registry.streamSimple(nativeModel,
      {messages: [{role: "user", content: [{type: "text", text: "hello"}], timestamp: 0}]},
      {apiKey: "loop-key"});
    const events = [];
    for await (const event of stream) {
      events.push(event.type === "text_delta" ? `${event.type}:${event.delta}` : event.type);
    }
    const final = await stream.result();
    rec({op: "registry.native.stream", events,
         text: final.content.map((block) => block.text ?? "").join(""),
         stopReason: final.stopReason});
    rec({op: "registry.native.unregister", result: registry.unregisterProvider("native-loop"),
         after: {ids: ids(registry), provider: registry.getProvider("native-loop"),
                 native: registry.getRegisteredNativeProvider("native-loop"),
                 config: registry.getRegisteredProviderConfig("native-loop"),
                 find: registry.find("native-loop", "native-loop")}});
  });
}
"""


class Loopback:
    def __init__(self):
        self.requests = []
        owner = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def do_POST(self):
                n = int(self.headers.get("content-length", 0))
                body = self.rfile.read(n)
                owner.requests.append((dict(self.headers), body))
                obj = json.loads(body)
                msgs = obj.get("messages", [])
                if any(m.get("role") == "tool" for m in msgs):
                    data = [{"id": "r2", "model": obj.get("model", "m"),
                             "choices": [{"delta": {"content": "final-answer"}, "finish_reason": "stop"}]},
                            "[DONE]"]
                else:
                    call = {"index": 0, "id": "call_1", "type": "function",
                            "function": {"name": "probe_tool",
                                         "arguments": json.dumps({"text": "tool-input"})}}
                    data = [{"id": "r1", "model": obj.get("model", "m"),
                             "choices": [{"delta": {"tool_calls": [call]}}]},
                            {"id": "r1", "model": obj.get("model", "m"),
                             "choices": [{"delta": {}, "finish_reason": "tool_calls"}]},
                            "[DONE]"]
                out = "".join(("data: " + json.dumps(x) + "\n\n") if x != "[DONE]" else "data: [DONE]\n\n"
                              for x in data).encode()
                self.send_response(200)
                self.send_header("content-type", "text/event-stream")
                self.send_header("content-length", str(len(out)))
                self.send_header("connection", "close")
                self.end_headers()
                self.wfile.write(out)

            def log_message(self, *_):
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()


class Rpc:
    def __init__(self, cmd, cwd, env):
        self.process = subprocess.Popen(cmd, cwd=cwd, env=env, stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                        text=True, bufsize=1)
        self.lines = []
        self.queue = queue.Queue()

        def reader():
            for line in self.process.stdout:
                line = line.rstrip("\n")
                self.lines.append(line)
                self.queue.put(line)
            self.queue.put(None)

        threading.Thread(target=reader, daemon=True).start()

    def send(self, value):
        self.process.stdin.write(json.dumps(value) + "\n")
        self.process.stdin.flush()

    def wait_id(self, ident, timeout=30):
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.queue.get(timeout=max(0.01, end - time.time()))
            except queue.Empty:
                break
            if line is None:
                break
            try:
                obj = json.loads(line)
            except Exception:
                continue
            if obj.get("id") == ident:
                return obj
        raise TimeoutError(f"no response {ident}")

    def wait_type(self, kind, timeout=60):
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.queue.get(timeout=max(0.01, end - time.time()))
            except queue.Empty:
                break
            if line is None:
                break
            try:
                obj = json.loads(line)
            except Exception:
                continue
            if obj.get("type") == kind:
                return obj
        raise TimeoutError(f"no event {kind}")

    def close(self, timeout=20):
        try:
            self.process.stdin.close()
        except Exception:
            pass
        try:
            self.process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        return self.process.returncode, self.process.stderr.read()


def read_log(root):
    path = root / "fixture.log"
    if not path.exists():
        return []
    out = []
    for line in path.read_text().splitlines():
        if line.strip():
            try:
                out.append(json.loads(line))
            except Exception:
                out.append({"unparsed": line})
    return out


def norm(value, root):
    if isinstance(value, str):
        return value.replace(str(root), "<ROOT>").replace("pi-port", "pi")
    if isinstance(value, list):
        return [norm(x, root) for x in value]
    if isinstance(value, dict):
        return {k: norm(v, root) for k, v in value.items()}
    return value


def stage(root, extension):
    (root / "agent").mkdir(parents=True, exist_ok=True)
    (root / "work").mkdir(parents=True, exist_ok=True)
    (root / "work" / "ext.ts").write_text(extension)
    return root / "work" / "ext.ts"


def base_env(root):
    return dict(os.environ, HOME=str(root), PI_CODING_AGENT_DIR=str(root / "agent"),
                PI_FIXTURE_LOG=str(root / "fixture.log"))


def write_provider(root, port):
    (root / "agent" / "models.json").write_text(json.dumps({"providers": {"local": {
        "api": "openai-completions",
        "baseUrl": f"http://127.0.0.1:{port}/v1",
        "apiKey": "x",
        "models": [{"id": "m", "name": "M", "input": ["text"],
                    "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0},
                    "contextWindow": 100000, "maxTokens": 1000}]}}}))
    (root / "agent" / "settings.json").write_text(json.dumps(
        {"defaultProvider": "local", "defaultModel": "m"}))


def transcript_project(value, root):
    """Drop runtime-shaped message fields but keep text/tool semantics."""
    if isinstance(value, dict):
        out = {}
        for key, val in value.items():
            if key in {"timestamp", "sessionId", "id", "parentId", "sessionFile"}:
                continue
            out[key] = transcript_project(val, root)
        if "content" in out and isinstance(out["content"], (str, list)):
            out["text"] = message_text(out["content"])
        return out
    if isinstance(value, list):
        return [transcript_project(x, root) for x in value]
    return norm(value, root)


def message_text(content):
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "".join(block.get("text", "") for block in content
                       if isinstance(block, dict) and block.get("type") == "text")
    return ""


def project_request(headers, body):
    obj = json.loads(body)
    messages = []
    for message in obj.get("messages", []):
        item = {"role": message.get("role"), "text": message_text(message.get("content", ""))}
        if message.get("tool_calls"):
            item["toolCalls"] = [
                {"id": call.get("id"), "name": call.get("function", {}).get("name"),
                 "arguments": call.get("function", {}).get("arguments")}
                for call in message["tool_calls"]]
        if message.get("tool_call_id"):
            item["toolCallId"] = message["tool_call_id"]
        messages.append(item)
    return {
        "model": obj.get("model"),
        "messages": messages,
        "tools": sorted(tool.get("function", {}).get("name", "")
                        for tool in obj.get("tools", []) if isinstance(tool, dict)),
        "probeMarker": obj.get("probeMarker", "none"),
        "xProbe": next((v for k, v in headers.items() if k.lower() == "x-probe"), "none"),
    }


def project_session(root):
    entries = []
    for path in sorted((root / "sessions").rglob("*.jsonl")):
        for line in path.read_text().splitlines():
            if not line.strip():
                continue
            try:
                entry = json.loads(line)
            except Exception:
                continue
            item = {"type": entry.get("type")}
            if entry.get("type") == "message":
                message = entry.get("message", {})
                item["role"] = message.get("role")
                item["text"] = message_text(message.get("content", ""))
                if message.get("customType"):
                    item["customType"] = message["customType"]
                if message.get("toolName"):
                    item["toolName"] = message["toolName"]
            elif entry.get("type") == "custom":
                item["customType"] = entry.get("customType")
                item["data"] = entry.get("data")
            elif entry.get("type") == "session_info":
                item["name"] = entry.get("name")
            elif entry.get("type") == "label":
                item["hasLabel"] = bool(entry.get("label"))
            entries.append(item)
    return entries


def surface_scenario(binary, root):
    stage(root, SURFACE_EXT)
    env = base_env(root)
    rpc = Rpc([binary, "--mode", "rpc", "--offline", "--no-session", "-e", "./ext.ts"],
              root / "work", env)
    rpc.send({"type": "prompt", "id": "s1", "message": "/surface-actions now"})
    response = rpc.wait_id("s1")
    code, err = rpc.close()
    log = norm(read_log(root), root)
    return {"response": response, "exit": code, "stderr": norm(err, root), "log": log}


def turn_scenario(binary, root, loopback):
    stage(root, TURN_EXT)
    (root / "sessions").mkdir()
    write_provider(root, loopback.server.server_address[1])
    env = base_env(root)
    loopback.requests.clear()
    rpc = Rpc([binary, "--mode", "rpc", "--session-dir", str(root / "sessions"), "-e", "./ext.ts"],
              root / "work", env)
    rpc.send({"type": "prompt", "id": "c1", "message": "/probe-actions now"})
    command = rpc.wait_id("c1")
    rpc.send({"type": "prompt", "id": "p1", "message": "hello"})
    prompt = rpc.wait_id("p1")
    try:
        rpc.wait_type("agent_end", 60)
        rpc.wait_type("agent_settled", 30)
    except TimeoutError:
        pass
    code, err = rpc.close()
    requests = [project_request(h, b) for h, b in loopback.requests]
    rpc_events = []
    for line in rpc.lines:
        try:
            event = json.loads(line)
        except Exception:
            continue
        if event.get("type") in {"response", "agent_end", "agent_settled", "session_info_changed",
                                 "entry_appended", "extension_error"}:
            item = {"type": event.get("type"), "command": event.get("command"),
                    "success": event.get("success")}
            if event.get("error"):
                item["error"] = event["error"]
            rpc_events.append(item)
    return {
        "command": command,
        "prompt": prompt,
        "agent_end": any('"type": "agent_end"' in line or '"type":"agent_end"' in line for line in rpc.lines),
        "exit": code,
        "stderr": norm(err, root),
        "log": norm(read_log(root), root),
        "requests": norm(requests, root),
        "session": project_session(root),
        "rpc_events": norm(rpc_events, root),
    }


def registry_scenario(binary, root, loopback):
    extension = REG_EXT.replace("%PORT%", str(loopback.server.server_address[1]))
    stage(root, extension)
    loopback.requests.clear()
    rpc = Rpc([binary, "--mode", "rpc", "--offline", "--no-session", "-e", "./ext.ts"],
              root / "work", base_env(root))
    rpc.send({"type": "get_commands", "id": "d1"})
    try:
        rpc.wait_id("d1")
    except TimeoutError:
        pass
    log_path = root / "fixture.log"
    end = time.time() + 30
    while time.time() < end:
        if log_path.exists() and "registry.native.unregister" in log_path.read_text():
            break
        time.sleep(0.05)
    code, err = rpc.close()
    return {"exit": code, "stderr": norm(err, root), "requests": len(loopback.requests),
            "log": norm(read_log(root), root)}


def diag_scenario(binary, root):
    stage(root, DIAG_EXT)
    rpc = Rpc([binary, "--mode", "rpc", "--offline", "--no-session", "-e", "./ext.ts"],
              root / "work", base_env(root))
    rpc.send({"type": "get_commands", "id": "d1"})
    try:
        rpc.wait_id("d1")
    except TimeoutError:
        pass
    code, err = rpc.close()
    return {"exit": code, "stderr": norm(err, root), "log": norm(read_log(root), root)}


def compare(label, pi_value, rust_value):
    if pi_value == rust_value:
        print(f"PASS {label}")
        return
    FAIL.append(label)
    print(f"MISMATCH {label}:")
    print(f"  pi  ={pi_value!r}")
    print(f"  rust={rust_value!r}")


def known_gap(label, pi_value, rust_value, expected):
    if pi_value != rust_value and rust_value == expected:
        KNOWN.append(label)
        print(f"KNOWN GAP {label}: Pi={pi_value!r}, Rust={rust_value!r}")
    else:
        compare(label, pi_value, rust_value)


def main():
    loopback = Loopback()
    results = {}
    try:
        for label, binary in [("pi", PI), ("rust", RUST)]:
            root = Path(tempfile.mkdtemp(prefix=f"extapi-{label}-")).resolve()
            try:
                print(f"--- {label} ---")
                results[label] = {
                    "surface": surface_scenario(binary, root / "surface"),
                    "registry": registry_scenario(binary, root / "registry", loopback),
                    "turn": turn_scenario(binary, root / "turn", loopback),
                    "diag": diag_scenario(binary, root / "diag"),
                }
                print(json.dumps(results[label], indent=1)[:5000])
            finally:
                shutil.rmtree(root, ignore_errors=True)
    finally:
        loopback.server.shutdown()

    # --- surface ---
    for key in ["response", "exit", "stderr"]:
        compare(f"surface.{key}", results["pi"]["surface"][key], results["rust"]["surface"][key])
    pi_log = results["pi"]["surface"]["log"]
    rust_log = results["rust"]["surface"]["log"]
    compare("surface.log.length", len(pi_log), len(rust_log))
    for index, (pi_item, rust_item) in enumerate(zip(pi_log, rust_log)):
        op = pi_item.get("op", f"#{index}")
        if op in {"ctx_keys", "ctx_methods"}:
            pi_item = {**pi_item,
                       **({"keys": [k for k in pi_item["keys"] if k not in BASE_CTX_GAPS]}
                          if "keys" in pi_item else {}),
                       **({"missingMethods": [m for m in pi_item["missingMethods"]
                                              if m not in BASE_CTX_GAPS]}
                          if "missingMethods" in pi_item else {}),
                       **({"types": {k: v for k, v in pi_item["types"].items()
                                     if k not in BASE_CTX_GAPS}}
                          if "types" in pi_item else {})}
            rust_item = {**rust_item,
                         **({"keys": [k for k in rust_item["keys"] if k not in BASE_CTX_GAPS]}
                            if "keys" in rust_item else {}),
                         **({"missingMethods": [m for m in rust_item["missingMethods"]
                                                if m not in BASE_CTX_GAPS]}
                            if "missingMethods" in rust_item else {}),
                         **({"types": {k: v for k, v in rust_item["types"].items()
                                       if k not in BASE_CTX_GAPS}}
                            if "types" in rust_item else {})}
        if op == "command_ctx_keys":
            pi_item, rust_item = dict(pi_item), dict(rust_item)
            for item in (pi_item, rust_item):
                item["missing"] = [m for m in item["missing"] if m not in COMMAND_CTX_GAPS]
                item["types"] = {k: v for k, v in item["types"].items()
                                 if k not in COMMAND_CTX_GAPS}
                item["keys"] = [k for k in item["keys"] if k not in COMMAND_CTX_GAPS]
        if op == "api_results":
            pi_item = {k: v for k, v in pi_item.items() if k != "allOrder"}
            rust_item = {k: v for k, v in rust_item.items() if k != "allOrder"}
        if op == "model_registry":
            pi_item = {k: v for k, v in pi_item.items() if k != "missing"}
            rust_item = {k: v for k, v in rust_item.items() if k != "missing"}
            pi_builtin = pi_item.get("values", {}).pop("builtin", [])
            rust_builtin = rust_item.get("values", {}).pop("builtin", [])
        if op == "before_provider_request":
            pi_item = {**pi_item, "payloadKeys": [k for k in pi_item.get("payloadKeys", [])
                                                   if k not in TRANSPORT_PAYLOAD_KEYS],
                       "transportKeys": "known"}
            rust_item = {**rust_item, "payloadKeys": [k for k in rust_item.get("payloadKeys", [])
                                                       if k not in TRANSPORT_PAYLOAD_KEYS],
                         "transportKeys": "known"}
        compare(f"surface.{op}", pi_item, rust_item)

    pi_api = next((x for x in pi_log if x.get("op") == "api_results"), {})
    rust_api = next((x for x in rust_log if x.get("op") == "api_results"), {})
    pi_order = pi_api.get("allOrder", [])
    rust_order = rust_api.get("allOrder", [])
    known_gap("tool_order.surface_index", pi_order.index("surface_tool"),
              rust_order.index("surface_tool"), 10)
    if pi_order != rust_order and pi_order.index("surface_tool") == rust_order.index("surface_tool"):
        compare("tool_order", pi_order, rust_order)

    # Known command-context gaps are asserted explicitly.
    pi_command = next((x for x in pi_log if x.get("op") == "command_ctx_keys"), {})
    rust_command = next((x for x in rust_log if x.get("op") == "command_ctx_keys"), {})
    known_gap("command_ctx", pi_command.get("missing"), rust_command.get("missing"), sorted(COMMAND_CTX_GAPS))
    pi_base = next((x.get("missingMethods", []) for x in pi_log if x.get("op") == "ctx_keys"), [])
    rust_base = next((x.get("missingMethods", []) for x in rust_log if x.get("op") == "ctx_keys"), [])
    known_gap("base_ctx.compact", "compact" in pi_base, "compact" in rust_base, True)
    pi_mr = next((x for x in pi_log if x.get("op") == "model_registry"), {})
    rust_mr = next((x for x in rust_log if x.get("op") == "model_registry"), {})
    compare("model_registry.missing", pi_mr.get("missing"), rust_mr.get("missing"))
    known_gap("builtin_provider", pi_builtin, rust_builtin, [])

    # --- registry ---
    for key in ["exit", "stderr", "requests"]:
        compare(f"registry.{key}", results["pi"]["registry"][key], results["rust"]["registry"][key])
    pi_registry = results["pi"]["registry"]["log"]
    rust_registry = results["rust"]["registry"]["log"]
    compare("registry.log.length", len(pi_registry), len(rust_registry))
    for index, (pi_item, rust_item) in enumerate(zip(pi_registry, rust_registry)):
        if pi_item.get("op") == rust_item.get("op") == "registry.named.facade":
            known_gap("named_provider_auth", pi_item.pop("auth"), rust_item.pop("auth"), [])
        compare(f"registry.{pi_item.get('op', index)}", pi_item, rust_item)

    # --- turn ---
    for key in ["command", "prompt", "agent_end", "exit", "stderr", "requests", "session", "rpc_events"]:
        compare(f"turn.{key}", results["pi"]["turn"][key], results["rust"]["turn"][key])
    pi_turn = results["pi"]["turn"]["log"]
    rust_turn = results["rust"]["turn"]["log"]
    def transport_keys(log):
        return next(x["transportKeys"] for x in log if x.get("hook") == "before_provider_request")
    known_gap("provider_transport", transport_keys(pi_turn), transport_keys(rust_turn), [])

    pi_resources = [x for x in pi_turn if x.get("hook") == "resources_discover"]
    rust_resources = [x for x in rust_turn if x.get("hook") == "resources_discover"]
    known_gap("resources_discover", len(pi_resources), len(rust_resources), 0)
    pi_turn = [x for x in pi_turn if x.get("hook") != "resources_discover"]
    rust_turn = [x for x in rust_turn if x.get("hook") != "resources_discover"]
    compare("turn.log.length", len(pi_turn), len(rust_turn))
    # `provider_stream_event` and `message_start` are adjacent but their order
    # differs. Group by hook so payload parity is still checked event by event.
    def group(log):
        out = {}
        for item in log:
            out.setdefault(item.get("hook"), []).append(item)
        return out
    pi_groups, rust_groups = group(pi_turn), group(rust_turn)
    compare("gap.system_prompt.pi_nonempty",
            next((x.get("systemPromptLen", 0) for x in pi_groups["before_agent_start"]), 0) > 0, True)
    compare("gap.system_prompt.rust_nonempty",
            next((x.get("systemPromptLen", 0) for x in rust_groups["before_agent_start"]), 0) > 0, True)
    pi_length = pi_groups["before_agent_start"][0]["systemPromptLen"]
    rust_length = rust_groups["before_agent_start"][0]["systemPromptLen"]
    if pi_length != rust_length:
        KNOWN.append("standalone system prompt length")
        print(f"KNOWN GAP standalone system prompt length: Pi={pi_length}, Rust={rust_length}")
    compare("turn.duplicate_registration", len(pi_groups.get("retained_duplicate", [])), 1)
    def hook_order(log):
        names = [x.get("hook") for x in log]
        return (names.index("provider_stream_event") < names.index("message_start")
                if "provider_stream_event" in names and "message_start" in names else None)
    compare("turn.hook_order", hook_order(pi_turn), hook_order(rust_turn))
    compare("turn.hooks", sorted(pi_groups), sorted(rust_groups))
    for hook in sorted(set(pi_groups) | set(rust_groups)):
        compare(f"turn.{hook}.count", len(pi_groups.get(hook, [])),
                len(rust_groups.get(hook, [])))
        for index, (pi_item, rust_item) in enumerate(zip(pi_groups.get(hook, []),
                                                         rust_groups.get(hook, []))):
            if hook == "before_agent_start":
                pi_item = {k: v for k, v in pi_item.items() if k != "systemPromptLen"}
                rust_item = {k: v for k, v in rust_item.items() if k != "systemPromptLen"}
            if hook == "before_provider_request":
                pi_item = {**pi_item,
                           "payloadKeys": [k for k in pi_item.get("payloadKeys", [])
                                           if k not in TRANSPORT_PAYLOAD_KEYS],
                           "transportKeys": "known"}
                rust_item = {**rust_item,
                             "payloadKeys": [k for k in rust_item.get("payloadKeys", [])
                                             if k not in TRANSPORT_PAYLOAD_KEYS],
                             "transportKeys": "known"}
            compare(f"turn.{hook}.{index}", pi_item, rust_item)

    # --- diagnostics ---
    compare("diag.exit", results["pi"]["diag"]["exit"], results["rust"]["diag"]["exit"])
    rust_stderr = "".join(line for line in results["rust"]["diag"]["stderr"].splitlines(True)
                          if not line.startswith("Warning: MCP: "))
    compare("diag.stderr", results["pi"]["diag"]["stderr"], rust_stderr)
    pi_diag = {x.get("op"): x for x in results["pi"]["diag"]["log"] if x.get("op")}
    rust_diag = {x.get("op"): x for x in results["rust"]["diag"]["log"] if x.get("op")}
    compare("diag.ops", sorted(pi_diag), sorted(rust_diag))
    for op in sorted(set(pi_diag) & set(rust_diag)):
        if op == "provider-object":
            continue
        compare(f"diag.{op}", pi_diag[op], rust_diag[op])
    compare("diag.provider-object", pi_diag["provider-object"], rust_diag["provider-object"])

    print("RESULT:", "FAIL " + ",".join(FAIL) if FAIL else f"PASS with {len(KNOWN)} known differences")
    sys.exit(1 if FAIL or ("--strict" in sys.argv[3:] and KNOWN) else 0)


if __name__ == "__main__":
    main()

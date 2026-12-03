"""Round 8: extension API. Each case logs what the extension observes to out.log."""
import json

CASES = []

PRELUDE = '''import {appendFileSync} from "node:fs";
import {Type} from "typebox";
const VOLATILE = /^(timestamp|id|parentId|toolCallId|sessionId|sessionFile|signal|systemPrompt|preamble|description|path|baseDir|responseId|durationMs|startedAt|endedAt|cwd|promptSnippet|promptGuidelines|sourceInfo|filePath)$/i;
const scrub = (v, d = 0) => {
  if (typeof v === "function") return "<fn>";
  if (v === undefined) return "<undef>";
  if (v === null || typeof v !== "object") return v;
  if (d > 7) return "<deep>";
  if (Array.isArray(v)) return v.map(x => scrub(x, d + 1));
  const o = {};
  for (const k of Object.keys(v).sort()) o[k] = VOLATILE.test(k) ? "<v>" : scrub(v[k], d + 1);
  return o;
};
const log = (label, value) => appendFileSync("out.log", label + " " + JSON.stringify(scrub(value)) + "\\n");
const tryLog = async (label, make) => { try { log(label, await make()); } catch (e) { log(label + " THREW", String(e.message ?? e)); } };
'''
ECHO = ('pi.registerTool({name:"probe", label:"Probe", description:"d", parameters:Type.Object({v:Type.Optional(Type.String())}),'
        ' async execute(id, params, signal, onUpdate, ctx) { %s } });')
RUN = [["probe", {"v": "x"}]]


def add(name, body, calls=None, prompt="hello", args=(), files=None, **kw):
    source = PRELUDE + "export default function (pi) {\n" + body + "\n}\n"
    all_files = dict({"ext.ts": source, "f": "file-body\n"}, **(files or {}))
    kwargs = dict(files=all_files, args=("-e", "ext.ts", *args), **kw)
    if calls is not None:
        CASES.append(Case("ext_" + name, calls=calls, **kwargs))
    else:
        CASES.append(Case("ext_" + name, prompt=prompt, **kwargs))


def tool(name, execute, calls=RUN, extra="", **kw):
    add(name, ECHO % execute + extra, calls=calls, **kw)


# What the extension can see.
for event in ("session_start", "resources_discover", "input", "before_agent_start", "agent_start", "turn_start",
              "context", "before_provider_request", "after_provider_response", "message_start", "message_update",
              "message_end", "tool_execution_start", "tool_execution_end", "tool_call", "tool_result", "turn_end",
              "agent_end", "agent_settled", "session_shutdown", "model_select"):
    body = 'pi.on("%s", (e) => { log("%s", e); });' % (event, event)
    if event == "before_provider_request":
        body = 'pi.on("before_provider_request", (e) => { log("keys", Object.keys(e.payload).sort()); });'
    add("event_" + event, ECHO % 'return {content:[{type:"text", text:"ok"}], details:{n:1}};' + body, calls=RUN)
order = "".join('pi.on("%s", () => log("%s", 0));' % (n, n) for n in (
    "session_start", "input", "before_agent_start", "agent_start", "turn_start", "context", "message_start",
    "message_end", "tool_execution_start", "tool_call", "tool_result", "tool_execution_end", "turn_end", "agent_end",
    "agent_settled", "session_shutdown"))
add("event_order", ECHO % 'return {content:[{type:"text", text:"ok"}], details:{}};' + order, calls=RUN + RUN)

# Read-only APIs, called from inside a tool.
QUERIES = {
    "all_tools": "pi.getAllTools()", "active_tools": "pi.getActiveTools()", "commands": "pi.getCommands()",
    "thinking": "pi.getThinkingLevel()", "session_name": "pi.getSessionName()", "flag_unknown": "pi.getFlag('nope')",
    "entries": "ctx.sessionManager.getEntries()", "branch": "ctx.sessionManager.getBranch()",
    "leaf": "ctx.sessionManager.getLeafEntry()", "header": "ctx.sessionManager.getHeader()",
    "tree": "ctx.sessionManager.getTree()", "context_usage": "ctx.getContextUsage()", "model": "ctx.model",
    "idle": "ctx.isIdle()", "trusted": "ctx.isProjectTrusted()", "pending": "ctx.hasPendingMessages()",
    "mode": "ctx.mode", "has_ui": "ctx.hasUI", "ctx_keys": "Object.keys(ctx).sort()",
    "pi_keys": "Object.keys(pi).sort()", "model_find": "ctx.modelRegistry.find('mock','echo')",
    "model_missing": "ctx.modelRegistry.find('mock','ghost')", "model_available": "ctx.modelRegistry.getAvailable().length",
    "api_key": "ctx.modelRegistry.getApiKeyAndHeaders(ctx.model)", "tools_callable": "ctx.tools?.map(t => t.name)",
    "prompt_length": "typeof ctx.getSystemPrompt()", "prompt_options": "Object.keys(ctx.getSystemPromptOptions?.() ?? {}).sort()",
    "scoped": "ctx.scopedModels", "settings": "typeof ctx.settings",
}
for name, expression in QUERIES.items():
    tool("query_" + name, 'await tryLog("%s", () => %s); return {content:[{type:"text", text:"ok"}], details:{}};' % (name, expression))

# Odd tool results.
RESULTS = {
    "nothing": "return;", "null": "return null;", "string": 'return "just text";', "empty_object": "return {};",
    "no_details": 'return {content:[{type:"text", text:"t"}]};', "no_content": "return {details:{a:1}};",
    "content_string": 'return {content:"plain", details:{}};', "empty_content": "return {content:[], details:{}};",
    "number_text": "return {content:[{type:'text', text:5}], details:{}};",
    "unknown_block": "return {content:[{type:'hologram', data:1}], details:{}};",
    "null_block": "return {content:[null], details:{}};",
    "is_error": 'return {content:[{type:"text", text:"flagged"}], isError:true, details:{}};',
    "two_blocks": 'return {content:[{type:"text", text:"a"},{type:"text", text:"b"}], details:{}};',
    "huge": 'return {content:[{type:"text", text:"h".repeat(200000)}], details:{}};',
    "cyclic_details": 'const d = {}; d.self = d; return {content:[{type:"text", text:"c"}], details:d};',
    "bigint_details": 'return {content:[{type:"text", text:"c"}], details:{n:1n}};',
    "lone_image": 'return {content:[{type:"image", data:"aGk=", mimeType:"image/png"}], details:{}};',
    "throw_string": 'throw "plain-string-boom";', "throw_null": "throw null;",
    "throw_object": 'throw {code: 7};', "reject": 'return Promise.reject(new Error("rejected"));',
    "terminate": 'return {content:[{type:"text", text:"bye"}], details:{}, terminate:true};',
    "updates": 'onUpdate?.({content:[{type:"text", text:"u1"}], details:{}}); onUpdate?.({content:[], details:{k:2}}); return {content:[{type:"text", text:"final"}], details:{}};',
}
for name, execute in RESULTS.items():
    tool("result_" + name, execute, extra='pi.on("tool_result", e => log("result", {content:e.content, isError:e.isError, details:name_ok(e)}));'
         if False else 'pi.on("tool_execution_update", e => log("update", e.partialResult));')

# Hooks that change things.
OK = 'log("params", params); return {content:[{type:"text", text:"v=" + params.v}], details:{}};'
HOOKS = {
    "mutate_input": 'pi.on("tool_call", e => { e.input.v = "mutated"; });',
    "mutate_input_type": 'pi.on("tool_call", e => { e.input.v = 9; });',
    "mutate_input_extra": 'pi.on("tool_call", e => { e.input.zzz = 1; delete e.input.v; });',
    "block_no_reason": 'pi.on("tool_call", () => ({block:true}));',
    "block_empty_reason": 'pi.on("tool_call", () => ({block:true, reason:""}));',
    "block_false": 'pi.on("tool_call", () => ({block:false, reason:"ignored"}));',
    "call_throws": 'pi.on("tool_call", () => { throw new Error("CALL-BOOM"); });',
    "two_blockers": 'pi.on("tool_call", () => ({block:true, reason:"first"})); pi.on("tool_call", () => { log("second","ran"); return {block:true, reason:"second"}; });',
    "replace_content": 'pi.on("tool_result", () => ({content:[{type:"text", text:"replaced"}]}));',
    "replace_error_flag": 'pi.on("tool_result", () => ({isError:true}));',
    "replace_empty": 'pi.on("tool_result", () => ({}));',
    "result_throws": 'pi.on("tool_result", () => { throw new Error("RESULT-BOOM"); });',
    "result_chain": 'pi.on("tool_result", e => ({content:[{type:"text", text:e.content[0].text + "+1"}]})); pi.on("tool_result", e => ({content:[{type:"text", text:e.content[0].text + "+2"}]}));',
}
for name, hook in HOOKS.items():
    tool("hook_" + name, OK, extra=hook)
INPUT = {
    "transform": 'return {action:"transform", text:"changed:" + e.text};', "handled": 'return {action:"handled"};',
    "continue": 'return {action:"continue"};', "empty": 'return {action:"transform", text:""};',
    "junk": 'return {action:"dance"};', "string": 'return "x";', "throws": 'throw new Error("INPUT-BOOM");',
}
for name, body in INPUT.items():
    add("input_" + name, 'pi.on("input", e => { %s });' % body)
BEFORE = {
    "message": 'return {message:{customType:"n", content:"injected", display:true}};',
    "message_no_content": 'return {message:{customType:"n"}};', "prompt": 'return {systemPrompt:"REPLACED"};',
    "empty_prompt": 'return {systemPrompt:""};', "throws": 'throw new Error("BEFORE-BOOM");',
}
for name, body in BEFORE.items():
    add("before_" + name, 'pi.on("before_agent_start", () => { %s });' % body)
CONTEXT = {
    "drop_all": "return {messages: []};", "duplicate": "return {messages:[...e.messages, ...e.messages]};",
    "mutate_in_place": 'for (const m of e.messages) if (m.role === "user") m.content = "in-place";',
    "bad_return": "return {messages: 5};", "append_custom": 'return {messages:[...e.messages, {role:"custom", customType:"c", content:"added", display:false, timestamp:1}]};',
}
for name, body in CONTEXT.items():
    add("context_" + name, 'pi.on("context", e => { %s });' % body)

# Actions.
ACTIONS = {
    "append_entry": 'pi.appendEntry("kind", {a:1}); await tryLog("entries", () => ctx.sessionManager.getEntries().filter(e => e.type === "custom"));',
    "append_entry_nothing": 'await tryLog("append", () => pi.appendEntry("kind"));',
    "set_name": 'pi.setSessionName("  spaced  "); log("name", pi.getSessionName());',
    "set_name_empty": 'await tryLog("set", () => pi.setSessionName("")); log("name", pi.getSessionName());',
    "set_label": 'const id = ctx.sessionManager.getEntries()[0].id; await tryLog("label", () => pi.setLabel(id, "mark")); log("get", ctx.sessionManager.getLabel(id));',
    "set_label_bad": 'await tryLog("label", () => pi.setLabel("ghost", "mark"));',
    "active_unknown": 'pi.setActiveTools(["probe","ghost"]); log("active", pi.getActiveTools());',
    "active_empty": 'pi.setActiveTools([]); log("active", pi.getActiveTools());',
    "active_duplicate": 'pi.setActiveTools(["read","read","probe"]); log("active", pi.getActiveTools());',
    "thinking_junk": 'await tryLog("set", () => pi.setThinkingLevel("ultra")); log("level", pi.getThinkingLevel());',
    "thinking_high": 'pi.setThinkingLevel("high"); log("level", pi.getThinkingLevel());',
    "set_model_bad": 'await tryLog("set", () => pi.setModel({provider:"x", id:"y"}));',
    "exec_ok": 'await tryLog("exec", () => pi.exec("sh", ["-c", "echo out; echo err >&2; exit 2"]));',
    "exec_missing": 'await tryLog("exec", () => pi.exec("definitely-not-here", []));',
    "exec_timeout": 'await tryLog("exec", () => pi.exec("sleep", ["5"], {timeout: 200}));',
    "exec_cwd": 'await tryLog("exec", () => pi.exec("pwd", [], {cwd: "/"}));',
    "notify": 'ctx.ui.notify("note", "info"); log("done", 1);',
    "confirm": 'await tryLog("confirm", () => ctx.ui.confirm("t","m"));',
    "select": 'await tryLog("select", () => ctx.ui.select("t",["a"]));',
    "input": 'await tryLog("input", () => ctx.ui.input("t"));',
    "editor": 'await tryLog("editor", () => ctx.ui.editor("t","p"));',
    "editor_text": 'ctx.ui.setEditorText("abc"); log("text", ctx.ui.getEditorText());',
    "theme": 'await tryLog("theme", () => Object.keys(ctx.ui.theme ?? {}).length > 0); await tryLog("all", () => ctx.ui.getAllThemes().length > 0);',
    "nested_missing": 'await tryLog("nested", () => ctx.executeTool("ghost", {}));',
    "nested_invalid": 'await tryLog("nested", () => ctx.executeTool("read", {}));',
    "nested_self": 'if (params.v === "x") await tryLog("nested", () => ctx.executeTool("probe", {v:"y"}));',
    "nested_read": 'await tryLog("nested", () => ctx.executeTool("read", {path:"f"}));',
    "abort": 'ctx.abort();', "shutdown": 'ctx.shutdown();',
    "send_message": 'pi.sendMessage({customType:"s", content:"sent", display:true});',
    "send_message_next": 'pi.sendMessage({customType:"s", content:"sent", display:true}, {deliverAs:"nextTurn"});',
    "send_message_trigger": 'if (params.v === "x") pi.sendMessage({customType:"s", content:"trig", display:true}, {triggerTurn:true, deliverAs:"followUp"});',
    "send_user_steer": 'pi.sendUserMessage("steered", {deliverAs:"steer"});',
    "send_user_followup": 'if (params.v === "x") pi.sendUserMessage("followed", {deliverAs:"followUp"});',
    "send_user_no_mode": 'await tryLog("send", () => pi.sendUserMessage("bare"));',
    "register_during": 'pi.registerTool({name:"late", label:"l", description:"d", parameters:Type.Object({}), async execute() { return {content:[], details:{}}; }}); log("active", pi.getActiveTools());',
}
for name, body in ACTIONS.items():
    tool("action_" + name, body + ' return {content:[{type:"text", text:"ok"}], details:{}};')

# Registration edge cases.
REG = {
    "duplicate_tool": ECHO % 'return {content:[{type:"text", text:"first"}], details:{}};' + ECHO % 'return {content:[{type:"text", text:"second"}], details:{}};',
    "override_read": 'pi.registerTool({name:"read", label:"r", description:"mine", parameters:Type.Object({path:Type.String()}), async execute() { return {content:[{type:"text", text:"MINE"}], details:{}}; }});',
    "no_parameters": 'pi.registerTool({name:"probe", label:"p", description:"d", async execute() { return {content:[{type:"text", text:"np"}], details:{}}; }});',
    "empty_name": 'pi.registerTool({name:"", label:"p", description:"d", parameters:Type.Object({}), async execute() {}});',
    "spaced_name": 'pi.registerTool({name:"has space", label:"p", description:"d", parameters:Type.Object({}), async execute() {}});',
    "no_execute": 'pi.registerTool({name:"probe", label:"p", description:"d", parameters:Type.Object({})});',
    "plain_schema": 'pi.registerTool({name:"probe", label:"p", description:"d", parameters:{type:"object", properties:{v:{type:"integer"}}, required:["v"]}, async execute(i,p) { log("p",p); return {content:[{type:"text", text:"ok"}], details:{}}; }});',
    "prepare_arguments": 'pi.registerTool({name:"probe", label:"p", description:"d", parameters:Type.Object({v:Type.String()}), prepareArguments:a => ({v:"prepared"}), async execute(i,p) { return {content:[{type:"text", text:p.v}], details:{}}; }});',
    "async_factory": 'return new Promise(r => setTimeout(() => { %s r(); }, 50));' % (ECHO % 'return {content:[{type:"text", text:"late-ok"}], details:{}};'),
    "bad_event": 'pi.on("no_such_event", () => {}); ' + ECHO % 'return {content:[{type:"text", text:"ok"}], details:{}};',
    "bad_handler": 'pi.on("agent_start", 5); ' + ECHO % 'return {content:[{type:"text", text:"ok"}], details:{}};',
}
for name, body in REG.items():
    calls = [["read", {"path": "f"}]] if name == "override_read" else RUN
    add("register_" + name, body, calls=calls)

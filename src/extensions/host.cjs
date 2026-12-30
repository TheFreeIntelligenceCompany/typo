// Ctrl+C and a closed terminal reach this process too. Typo ends it, after it has saved what an
// extension still answers, such as a renewed sign-in whose old token is used up.
for (const signal of ["SIGINT", "SIGHUP"]) process.on(signal, () => {});
// Trusted local Pi extensions share a module graph and tool state for the session.
const { registerHooks, stripTypeScriptTypes, createRequire } = require("node:module");
const { readFileSync, statSync } = require("node:fs");
const path = require("node:path");
const { fileURLToPath, pathToFileURL } = require("node:url");
const { EventEmitter } = require("node:events");
const { isDeepStrictEqual, stripVTControlCharacters } = require("node:util");
const plain = text => stripVTControlCharacters(String(text)).replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, "");
// Child processes and `fs.writeSync(1, …)` share this pipe. Every protocol frame
// starts with a record separator and a value only Typo and this process know, so
// text that a child process prints is never taken for a frame.
const frameMark = "\x1e" + process.env.TYPO_FRAME_MARK;
delete process.env.TYPO_FRAME_MARK;
const rawWrite = process.stdout.write.bind(process.stdout);
const write = frame => rawWrite(frameMark + frame);
process.stdout.write = process.stderr.write.bind(process.stderr);
// The protocol pipe stays open: ending or destroying stdout only finishes the
// caller's side, so `stream.pipeline` into it still resolves.
process.stdout.end = function (chunk, encoding, callback) {
    const done = [chunk, encoding, callback].find(value => typeof value === "function");
    if (chunk != null && typeof chunk !== "function")
        process.stderr.write(chunk, typeof encoding === "string" ? encoding : undefined);
    process.nextTick(() => { done?.(); this.emit("finish"); });
    return this;
};
process.stdout.destroy = process.stdout.destroySoon = function () { return this; };
const {randomBytes,randomUUID} = require("node:crypto");
const tools = new Map();
let reportExtensions = [];
let reportExtensionErrors = [];
// The events of docs/EXTENSIONS.md. Pi accepts any name, so a misspelled one is only a warning.
const EVENT_NAMES = new Set(`after_provider_response agent_before_settle agent_end agent_settled agent_start before_agent_start before_provider_headers before_provider_request cache_warming_decision context context_with_system input mcp_servers_change message_end message_start message_update model_select project_trust provider_stream_event resources_discover session_before_compact session_before_fork session_before_switch session_before_tree session_compact session_compact_failed session_info_changed session_shutdown session_start session_tree thinking_level_select tool_call tool_execution_end tool_execution_start tool_execution_update tool_result turn_end turn_start ui_prompt_end ui_prompt_start user_bash`.split(" "));
function rememberExtensionError(path,error,line=errorLine(path,error)) {
    const message=String(error instanceof Error ? error.message : error);
    if (reportExtensionErrors.length >= 100) reportExtensionErrors.shift();
    reportExtensionErrors.push({path,error:message,...(line && {line})});
}
// The first line of the extension's own file that the error's stack names.
function errorLine(path,error) {
    const stack = String(error?.stack ?? "");
    for (const name of [pathToFileURL(path).href,path]) {
        const at = stack.indexOf(name + ":");
        const line = at < 0 ? 0 : parseInt(stack.slice(at + name.length + 1),10);
        if (line > 0) return line;
    }
}
const toolSources = new Map();
const toolRenderState = new Map();
const markdownTransformers = [];
let rendererSession;
let themeApi, customUi, componentTools, transcriptApi, validationUrl, builtinCatalogApi;
let componentBindings;
let editorFactory, editorComponent, submittedEditorText, nativeEditorDraft;
let embeddedWorking;
function workingEditor(editor=editorComponent) {
    return editor?.embedWorkingStatus===true && typeof editor.setWorkingStatusIndicator==="function";
}
function updateEmbeddedWorking(state) {
    if(!workingEditor())return;
    if(!state.active) {
        if(embeddedWorking)editorComponent.setWorkingStatusIndicator(undefined);
        embeddedWorking=undefined;
    } else {
        const first=!embeddedWorking;
        embeddedWorking??={
            kind:"working",
            renderSpinnerInBorder(width){return componentTools.truncateToWidth(this.spinner,width,"");},
            renderInBorder(width){return componentTools.truncateToWidth(this.line,width,"");},
            render(width){return ["",this.renderInBorder(width)];},
            invalidate(){scheduleWidgets();}
        };
        const color=editorComponent.borderColor ?? themeApi.theme.getThinkingBorderColor(workingLevel ?? "off");
        embeddedWorking.spinner=state.verbatim ? state.frame : color(state.frame);
        embeddedWorking.line=(state.frame ? embeddedWorking.spinner+" " : "")+color(state.message);
        if(first)editorComponent.setWorkingStatusIndicator(embeddedWorking);
    }
    scheduleWidgets();
}
const nativeEditorInput=Symbol.for("typo.native-editor-input");
function replaceEditor(factory,data) {
    resizeWidgets(data.terminalSize?.columns,data.terminalSize?.rows);
    const text=editorComponent?.getText() ?? (data.editorDraft ? data.editorDraft.before+data.editorDraft.after : "");
    if(editorComponent && "focused" in editorComponent) editorComponent.focused=false;
    if(embeddedWorking && workingEditor())editorComponent.setWorkingStatusIndicator(undefined);
    embeddedWorking=undefined;
    nativeEditorDraft=text;
    editorFactory=factory;
    editorComponent=undefined;
    if(factory){
        const theme=themeApi.theme, color=name=>text=>theme.fg(name,text);
        const editorTheme={borderColor:color("borderMuted"),selectList:{
            selectedPrefix:color("accent"),selectedText:color("accent"),description:color("muted"),
            scrollInfo:color("muted"),noMatch:color("muted")
        }};
        const bindings=customUi.createKeybindings(componentBindings,componentTools.matchesKey);
        const component=factory({terminal:widgetTerminal,requestRender:scheduleWidgets},editorTheme,bindings);
        component.onSubmit=value=>{submittedEditorText=value;};
        component.onChange=()=>scheduleWidgets();
        component.setText(text);
        if(component.borderColor!==undefined)component.borderColor=editorTheme.borderColor;
        component.setPaddingX?.(runtimeState?.settings?.editorPaddingX ?? 1);
        component.setAutocompleteMaxVisible?.(runtimeState?.settings?.autocompleteMaxVisible ?? 5);
        component.setAutocompleteProvider?.(completionProvider ?? baseCompletion);
        if(component.actionHandlers instanceof Map){
            const delegate=()=>{component[nativeEditorInput]=true;};
            component.onEscape??=delegate;
            component.onCtrlD??=delegate;
            component.onPasteImage??=delegate;
            component.onExtensionShortcut??=()=>false;
            for(const action of Object.keys(bindings.getResolvedBindings())) if(action.startsWith("app."))component.actionHandlers.set(action,delegate);
        }
        editorComponent=component;
        if("focused" in component)component.focused=true;
    }
    write(JSON.stringify({workingStatus:{embedded:workingEditor()}})+"\n");
    publishWidgets();
    return text;
}
function editorEvent(request){
    if(!editorComponent)return {native:true};
    const editor=editorComponent;
    if(request.text!==nativeEditorDraft && request.text!==editor.getText())editor.setText(request.text);
    submittedEditorText=undefined;
    editor[nativeEditorInput]=false;
    if(request.data!==undefined)editor.handleInput?.(request.data);
    const result={text:editor.getText(),submit:submittedEditorText,native:editor[nativeEditorInput]};
    nativeEditorDraft=result.text;
    if(submittedEditorText!==undefined){editor.setText("");nativeEditorDraft="";}
    publishWidgets();
    return result;
}
function safeRendererLine(text) {
    // Raw component lines are normalized by the terminal renderer. Leave tabs
    // alone here so complete OSC/APC payloads stay byte-identical.
    return text;
}
function textRendererLine(text) {
    // Pi's Text component expands every tab, including tabs inside OSC/APC.
    // Widget lines are wrapped in Text before reaching the terminal.
    return text.replace(/\t/g,"   ");
}

const terminalInputListeners = new Set();
function inputListenerCount() {
    write(JSON.stringify({terminalInputListeners:terminalInputListeners.size}) + "\n");
}
function addTerminalInputListener(listener) {
    terminalInputListeners.add(listener);
    inputListenerCount();
    return () => { if (terminalInputListeners.delete(listener)) inputListenerCount(); };
}
function handleTerminalInput(data) {
    for (const handler of terminalInputListeners) {
        const result = handler(data);
        if (result?.consume) return "";
        if (result?.data !== undefined) data = result.data;
    }
    return data;
}
const terminalWidgets = new Map();
const terminalStatuses = new Map();
let toolsExpanded = false;
let workingStyle, workingLevel;
function publishWorkingStyle(level) {
    workingLevel=level;
    let style;
    try {
        style=themeApi.theme.getThinkingBorderColor(level)("X").split("X");
    } catch {
        // An extension can install a Theme with only its component's colors.
        style=["",""];
    }
    const encoded=JSON.stringify(style);
    if(encoded!==workingStyle) {
        workingStyle=encoded;
        write(JSON.stringify({workingStatus:{style}})+"\n");
    }
}
const widgetTerminal = {columns:80,rows:24};
let customHeader;
let customFooter;
function setTerminalHeader(factory,data) {
    resizeWidgets(data.terminalSize?.columns,data.terminalSize?.rows);
    customHeader?.dispose?.();
    customHeader=undefined;
    if (factory) {
        customHeader=factory({terminal:widgetTerminal,requestRender:scheduleWidgets},themeApi.theme);
        customHeader.setExpanded?.(toolsExpanded);
    }
    publishWidgets();
}
function updateToolsExpanded(expanded) {
    if(toolsExpanded===expanded) return;
    toolsExpanded=expanded;
    customHeader?.setExpanded?.(expanded);
    if(customHeader) scheduleWidgets();
}
let footerProviderCount = 0;
function createFooterData() {
    const fs = require("node:fs");
    const {spawnSync} = require("node:child_process");
    const git = (...args) => {
        const result = spawnSync("git", ["--no-optional-locks", ...args], {encoding:"utf8",stdio:["ignore","pipe","ignore"]});
        return result.status === 0 ? result.stdout.trim() : undefined;
    };
    let head, tables;
    for (let directory = process.cwd(); ; directory = path.dirname(directory)) {
        const marker = path.join(directory,".git");
        if (fs.existsSync(marker)) {
            try {
                let gitDir = marker;
                if (fs.statSync(marker).isFile()) {
                    const pointer = fs.readFileSync(marker,"utf8").trim();
                    if (!pointer.startsWith("gitdir: ")) break;
                    gitDir = path.resolve(directory,pointer.slice(8));
                }
                const candidate = path.join(gitDir,"HEAD");
                if (!fs.existsSync(candidate)) break;
                head = candidate;
                const common = path.join(gitDir,"commondir");
                const shared = fs.existsSync(common) ? path.resolve(gitDir,fs.readFileSync(common,"utf8").trim()) : gitDir;
                tables = path.join(shared,"reftable","tables.list");
            } catch { /* Unreadable repository metadata. */ }
            break;
        }
        if (directory === path.dirname(directory)) break;
    }
    const callbacks = new Set();
    function readBranch() {
        if (!head) return null;
        try {
            const ref = fs.readFileSync(head,"utf8").trim();
            if (ref === "ref: refs/heads/.invalid") return git("symbolic-ref","--quiet","--short","HEAD") ?? "detached";
            return ref.startsWith("ref: refs/heads/") ? ref.slice(16) : "detached";
        } catch { return null; }
    }
    let branch = readBranch();
    function refresh() {
        const next = readBranch();
        if (next === branch) return;
        branch = next;
        for (const callback of callbacks) {
            try {callback();} catch(error) {console.error("Footer branch listener failed:",error);}
        }
        scheduleWidgets();
    }
    const files = head ? [head] : [];
    if (tables && fs.existsSync(tables)) files.push(tables);
    for (const file of files) fs.watchFile(file,{persistent:false,interval:200},refresh);
    return {
        provider:{
            getGitBranch:()=>branch, getExtensionStatuses:()=>terminalStatuses,
            getAvailableProviderCount:()=>footerProviderCount,
            onBranchChange(callback){callbacks.add(callback);return ()=>callbacks.delete(callback);}
        },
        dispose(){for(const file of files) fs.unwatchFile(file,refresh);callbacks.clear();}
    };
}
function setTerminalFooter(factory,data) {
    resizeWidgets(data.terminalSize?.columns,data.terminalSize?.rows);
    customFooter?.component.dispose?.();
    customFooter?.data.dispose();
    customFooter=undefined;
    if(factory) {
        const data=createFooterData();
        try {
            const component=factory({terminal:widgetTerminal,requestRender:scheduleWidgets},themeApi.theme,data.provider);
            customFooter={component,data};
        } catch(error) {data.dispose();throw error;}
    }
    publishWidgets();
}
// A wrapper owns its items until selection, including extension-defined fields.
const completionFactories = [];
let completionProvider, completionTriggers = [], completionRequest, completionResult;
let completionGeneration=0;
let lastCompletionTask=Promise.resolve();
const completionContext = new (require("node:async_hooks").AsyncLocalStorage)();
const baseCompletion = {
    async getSuggestions(lines,cursorLine,cursorCol,options={}) {
        const state=completionContext.getStore();
        if(!state || state.controller.signal.aborted) return null;
        const line=(lines[cursorLine] ?? "").slice(0,cursorCol);
        const match=line.trimStart().match(/^\/(\S+) (.*)$/u);
        const command=match && commands.get(match[1]);
        if(!options.force && command?.getArgumentCompletions && !/(?:^|\s)@[^\s]*$/u.test(line)){
            const items=await command.getArgumentCompletions(match[2]);
            return Array.isArray(items) && items.length ? {items,prefix:match[2]} : null;
        }
        const before=[...lines.slice(0,cursorLine),line].join("\n");
        return new Promise(resolve=>{
            const token=++state.serial;
            state.delegates.set(token,{before,force:options.force??false,resolve});
            publishWidgets();
        });
    },
    shouldTriggerFileCompletion(lines,line,col){
        const before=(lines[line] ?? "").slice(0,col).trim();
        return !before.startsWith("/") || before.includes(" ");
    },
    applyCompletion(lines,cursorLine,cursorCol,item,prefix) {
        const current=lines[cursorLine], start=current.slice(0,cursorCol-prefix.length);
        let rest=current.slice(cursorCol);
        if ((prefix.startsWith('"') || prefix.startsWith('@"')) && item.value.endsWith('"') && rest.startsWith('"')) rest=rest.slice(1);
        const slash=prefix.startsWith("/") && !start.trim() && !prefix.slice(1).includes("/");
        const directory=item.label.endsWith("/");
        const suffix=slash || (prefix.startsWith("@") && !directory) ? " " : "";
        const inserted=(slash?"/":"")+item.value+suffix;
        const next=[...lines];
        next[cursorLine]=start+inserted+rest;
        return {lines:next,cursorLine,cursorCol:start.length+inserted.length-(directory && item.value.endsWith('"')?1:0)};
    }
};
function registerCompletion(factory) {
    cancelCompletion();
    completionFactories.push(factory);
    completionGeneration++;
    const triggers=new Set(["@","#"]);
    completionProvider=baseCompletion;
    for (const wrap of completionFactories) {
        completionProvider=wrap(completionProvider);
        for(const c of completionProvider.triggerCharacters ?? []) if(typeof c==="string" && c.length===1 && !/\s/.test(c)) triggers.add(c);
    }
    completionTriggers=[...triggers];
    publishWidgets();
}
function cancelCompletion(id) {
    if(id !== undefined && completionRequest?.id !== id) return;
    completionRequest?.controller.abort();
    for(const pending of completionRequest?.delegates.values() ?? [])pending.resolve(null);
    completionRequest=undefined;
    completionResult=undefined;
}
async function queryCompletion(request) {
    cancelCompletion();
    const controller=new AbortController();
    const state={id:request.id,controller,request,provider:completionProvider ?? baseCompletion,serial:0,delegates:new Map()};
    completionRequest=state;
    const previous=lastCompletionTask;
    const task=async()=>{
        await previous;
        if(controller.signal.aborted) return null;
        if(!request.force && !request.explicit && !request.lines[request.cursorLine].trimStart().startsWith("/")) {
            await new Promise(resolve=>setTimeout(resolve,20));
            if(controller.signal.aborted) return null;
        }
        try {
            const args=[request.lines,request.cursorLine,request.cursorCol];
            if(!request.force || (state.provider.shouldTriggerFileCompletion?.(...args) ?? true))
                return await completionContext.run(state,()=>state.provider.getSuggestions(...args,{signal:controller.signal,force:request.force}));
        } catch(error) {if(!controller.signal.aborted)terminalNotice("Autocomplete provider failed: "+(error?.message ?? error),"error");}
        return null;
    };
    lastCompletionTask=task();
    const result=await lastCompletionTask;
    if(controller.signal.aborted || completionRequest!==state) return;
    state.items=Array.isArray(result?.items) ? result.items.filter(item=>typeof item?.label==="string" && typeof item.value==="string") : [];
    state.prefix=typeof result?.prefix==="string" ? result.prefix : "";
    const exact=state.prefix ? state.items.findIndex(item=>item.value===state.prefix) : -1;
    const index=exact>=0 ? exact : state.items.findIndex(item=>item.value.startsWith(state.prefix));
    completionResult={id:state.id,prefix:state.prefix,selected:Math.max(0,index),items:state.items.map(({label,description})=>({label,description}))};
    publishWidgets();
}
function applyCompletion(request) {
    const state=completionRequest;
    if(!state || state.id!==request.id || !state.items?.[request.index]) return null;
    const {lines,cursorLine,cursorCol}=state.request;
    try {
        const result=state.provider.applyCompletion(lines,cursorLine,cursorCol,state.items[request.index],state.prefix);
        return Array.isArray(result?.lines) && result.lines.every(line=>typeof line==="string") ? result : null;
    } catch(error) {
        console.error("Applying autocomplete failed:",error);
        return null;
    } finally {cancelCompletion();}
}
let widgetRefresh;
let lastWidgetRows;
function publishWidgets() {
    if(widgetRefresh) clearImmediate(widgetRefresh);
    widgetRefresh=undefined;
    const layout={above:[],below:[]};
    if(editorComponent) {
        layout.editor=editorComponent.render(widgetTerminal.columns).slice(0,widgetTerminal.rows).map((line,row)=>{
            const marker=line.indexOf(componentTools.CURSOR_MARKER);
            if(marker!==-1){
                layout.editorCursor={row,col:Math.min(widgetTerminal.columns-1,componentTools.visibleWidth(line.slice(0,marker)))};
                line=line.replace(componentTools.CURSOR_MARKER,"");
            }
            return componentTools.truncateToWidth(safeRendererLine(line.replace(/[\r\n]/g," ")),widgetTerminal.columns,"");
        });
    }
    const argumentCommands=[...commands].filter(([,cmd])=>typeof cmd.getArgumentCompletions==="function").map(([key])=>key);
    if (argumentCommands.length) layout.completionArguments=argumentCommands;
    if(completionProvider || argumentCommands.length){
        if(completionProvider)layout.completionTriggers=completionTriggers;
        layout.completionGeneration=completionGeneration;
        layout.completion=completionResult;
        if(completionRequest?.delegates.size) {
            layout.baseRequest=completionRequest.id;
            layout.delegates=[...completionRequest.delegates].map(([token,{before,force}])=>({token,before,force}));
        }
    }
    for(const {component,placement} of terminalWidgets.values()) {
        const rows=component.render(widgetTerminal.columns);
        if(!Array.isArray(rows)) continue;
        for(const line of rows) {
            if(layout[placement].length>=widgetTerminal.rows) break;
            if(typeof line==="string") layout[placement].push(textRendererLine(line));
        }
    }
    if (customHeader) {
        layout.header=customHeader.render(widgetTerminal.columns).filter(line=>typeof line==="string").map(safeRendererLine);
    }
    if (customFooter) {
        layout.customFooter = true;
        layout.footer = customFooter.component.render(widgetTerminal.columns)
            .slice(0,widgetTerminal.rows).filter(line=>typeof line==="string").map(safeRendererLine);
    } else if (terminalStatuses.size) {
        layout.status = [...terminalStatuses].sort(([a],[b])=>a.localeCompare(b))
            .map(([,value])=>textRendererLine(value.replace(/[\r\n\t]/g," ").replace(/ +/g," ").trim())).join(" ");
    }
    const encoded=JSON.stringify(layout);
    if(encoded!==lastWidgetRows) {
        lastWidgetRows=encoded;
        write(JSON.stringify({widgetLayout:layout})+"\n");
    }
}
function scheduleWidgets() {
    if(!widgetRefresh) widgetRefresh=setImmediate(()=>{
        try {publishWidgets();} catch(e){console.error("Widget render failed:",e.message);}
    });
}
function resizeWidgets(columns,rows) {
    if(!columns || !rows || (columns===widgetTerminal.columns && rows===widgetTerminal.rows))return;
    Object.assign(widgetTerminal,{columns,rows});
    for(const {component} of terminalWidgets.values()) component.invalidate?.();
    customFooter?.component.invalidate?.();
    customHeader?.invalidate?.();
    editorComponent?.invalidate?.();
    if(terminalWidgets.size || customFooter || customHeader || editorComponent) scheduleWidgets();
}
function setTerminalWidget(key,content,options,data) {
    resizeWidgets(data.terminalSize?.columns,data.terminalSize?.rows);
    terminalWidgets.get(key)?.component.dispose?.();
    terminalWidgets.delete(key);
    if(content!==undefined) {
        const component=Array.isArray(content) ? {
            render:(width)=>{
                const rows=[];
                for(const line of content.slice(0,10)) rows.push(...new componentTools.Text(line,1,0).render(width));
                if(content.length>10) rows.push(...new componentTools.Text(themeApi.theme.fg("muted","... (widget truncated)"),1,0).render(width));
                return rows;
            },
        } : content({terminal:widgetTerminal,requestRender:scheduleWidgets},themeApi.theme);
        terminalWidgets.set(key,{component,placement:options?.placement==="belowEditor"?"below":"above"});
    }
    publishWidgets();
}
function clearWidgets() {
    workingLevel=workingStyle=undefined;
    write(JSON.stringify({workingStatus:{message:null,visible:true,indicator:null,style:null,embedded:false}})+"\n");
    const hadCompletion=Boolean(completionProvider);
    cancelCompletion();
    completionFactories.length=0;
    completionProvider=undefined;
    if(embeddedWorking && workingEditor())editorComponent.setWorkingStatusIndicator(undefined);
    embeddedWorking=undefined;
    const hadEditor=Boolean(editorComponent);
    editorFactory=editorComponent=undefined;
    if(!hadEditor && !hadCompletion && !terminalWidgets.size && !terminalStatuses.size && !customFooter && !customHeader)return;
    customHeader?.dispose?.();
    customHeader=undefined;
    customFooter?.component.dispose?.();
    customFooter?.data.dispose();
    customFooter=undefined;
    terminalStatuses.clear();
    for(const {component} of terminalWidgets.values()) component.dispose?.();
    terminalWidgets.clear();
    publishWidgets();
}
function renderTool(request, display) {
    const tool = tools.get(request.name);
    if (!tool) return {};
    const id = request.id;
    if (rendererSession!==display.session) {
        toolRenderState.clear();
        rendererSession=display.session;
    }
    const cached = toolRenderState.get(id) ?? {};
    cached.state ??= {};
    cached.args = request.args ?? cached.args ?? {};
    toolRenderState.set(id, cached);
    const result = {args:cached.args,hasResult:request.result!==undefined&&request.result!==null};
    const theme=themeApi.theme;
    const components = {};
    for (const method of ["renderCall", "renderResult"]) {
        if (typeof tool[method] !== "function" || (method === "renderResult" && !request.result)) continue;
        const ctx = {
            cwd:display.cwd, args:cached.args, toolCallId:id, expanded:display.expanded,
            argsComplete:true, executionStarted:true, isPartial:request.partial, isError:!!request.error,
            showImages:display.showImages, state:cached.state, lastComponent:cached[method], invalidate:()=>cached.refresh?.(),
        };
        try {
            const component = method === "renderCall" ? tool.renderCall(cached.args,theme,ctx) :
                tool.renderResult({content:request.result.content, details:request.result.details},
                    {expanded:ctx.expanded,isPartial:ctx.isPartial},theme,ctx);
            const lines = component.render(display.width);
            if (!Array.isArray(lines) || lines.some(line=>typeof line!=="string")) throw Error("Invalid rendered component");
            result[method] = lines.map(safeRendererLine).join("\n");
            cached[method] = component;
            components[method] = component;
        } catch { delete cached[method]; }
    }
    // Pi wraps default-shell tool renderers in Spacer(1) + Box(1,1,<status bg>).
    // Keep the raw call/result strings for renderers that opt into self-shell,
    // and expose the composed shell to the terminal transcript.
    if (tool.renderShell !== "self" && components.renderCall && (!request.result || components.renderResult)) {
        try {
            const bgName = request.partial ? "toolPendingBg" : request.error ? "toolErrorBg" : "toolSuccessBg";
            const box = new componentTools.Box(1, 1, text => theme.bg(bgName, text));
            if (components.renderCall) box.addChild(components.renderCall);
            if (components.renderResult) box.addChild(components.renderResult);
            result.renderShell = ["", ...box.render(display.width)].map(safeRendererLine).join("\n");
        } catch { delete result.renderShell; }
    }
    return result;
}
let catalog;
const hooks = new Map();
const messageRenderers = new Map();
const entryRenderers = new Map();
const controllers = new Map();
const requestContexts = new Map();
const commands = new Map();
let sessionCommands;
let sessionCommandList;
let sessionLlamaCommand;
let runtimeState;
// Bedrock's SDK payload uses Uint8Array for blobs. The Rust transport carries them as base64.
function convertBedrockBlobs(payload, convert) {
    function visit(block) {
        for (const source of [block.image?.source, block.document?.source, block.video?.source]) {
            if (source?.bytes !== undefined) source.bytes = convert(source.bytes);
        }
        const reasoning = block.reasoningContent;
        if (reasoning?.redactedContent !== undefined) reasoning.redactedContent = convert(reasoning.redactedContent);
        for (const part of block.toolResult?.content ?? []) visit(part);
    }
    for (const message of payload.messages ?? []) {
        for (const block of message.content ?? []) visit(block);
    }
}
function requireRuntime() {
    if (printDisposed) throw Error(STALE_CONTEXT_MESSAGE);
    if (!runtimeState) throw Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
    return runtimeState;
}

function selectThinkingLevel(model, requested) {
    if (!model?.reasoning) return "off";
    const levels = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
    const nearest = Math.max(0, levels.indexOf(requested));
    const order = [...levels.slice(nearest), ...levels.slice(0, nearest).reverse()];
    return order.find(level => {
        const mapped = model.thinkingLevelMap?.[level];
        return mapped !== null && (mapped !== undefined || (level !== "xhigh" && level !== "max"));
    }) ?? "off";
}
let scopedModels;
const shortcuts = new Map();
const flagValues = new Map();
const dialogs = new Map();
const STALE_CONTEXT_MESSAGE = "This extension ctx is stale after session replacement or reload. Do not use a captured pi or command ctx after ctx.newSession(), ctx.fork(), ctx.switchSession(), or ctx.reload(). For newSession, fork, and switchSession, move post-replacement work into withSession and use the ctx passed to withSession. For reload, do not use the old ctx after await ctx.reload().";
let staleMessage;
let printDisposed = false;
const handlerContexts = new WeakMap();

function assertActive(requestId) {
    const store = extensionContext.getStore();
    if (staleMessage && !store?.allowStale) throw Error(staleMessage);
    if (!controllers.has(requestId)) throw Error("Extension context is no longer active");
}
let uiPromptDepth = 0;
let activeUIPrompt;

// Standard error is drawn over in the terminal interface, so what must be seen is a notice.
// After its handler has returned an extension has no request to send it with; Typo then
// shows the notice above the message box.
function terminalNotice(message, notifyType, update) {
    const text = notifyType === "error" ? "Error: " + message : notifyType === "warning" ? "Warning: " + message : String(message);
    if (!update || update({type:"extension_ui_request",id:randomUUID(),method:"notify",message:text,notifyType}) === false)
        write(JSON.stringify({lateNotice:plain(text)}) + "\n");
}
function reportError(path,event,err,ctx,update) {
    rememberExtensionError(path,err);
    const error = err instanceof Error ? err.message : String(err);
    if (ctx.mode === "rpc") update({type:"extension_error",extensionPath:path,event,error});
    else if (ctx.mode === "tui") terminalNotice(`Extension error (${path}): ${plain(error)}`,"error",update);
    else console.error("Extension error (" + path + "): " + plain(error));
}

// Pi writes `appendEntry` at any time, including from a timer or an unawaited
// promise after the handler returned. Rust services session writes only while a
// request is in flight, so such entries go out, in call order, through the newest
// running request that can write session entries, or else at the start of the
// next one. `session_shutdown` is always sent to the host, and an in-place restart
// sends `flush_entries`, so entries waiting at the end of a session are written
// into it. Each late write names the session the extension saw; Rust refuses it
// in another session, and the refusal is reported. Rust parents a written entry
// to the leaf at that moment.
// ponytail: a process killed without session_shutdown loses waiting entries; a
// standalone write channel from the host would remove that window.
const lateEntries = [];
// Requests that can write session entries, while they run, oldest first.
const liveSessionStores = new Set();
function hideEntry(view, entry, previousLeaf) {
    if (!view || !Array.isArray(view.entries)) return;
    view.entries = view.entries.filter(item => item !== entry);
    if (view.leafId === entry.id) view.leafId = previousLeaf;
    const projectedIds = view.projection?.ids;
    const index = Array.isArray(projectedIds) ? projectedIds.lastIndexOf(entry.id) : -1;
    if (index >= 0) projectedIds.splice(index, 1);
}
function flushLateEntries(context, data) {
    if (!lateEntries.length || !context?.sessionActions || !controllers.has(context.requestId)
        || !Array.isArray(data?.entries)) return;
    const {ctx, update, requestId} = context;
    for (const {path, entry, view, expect} of lateEntries.splice(0)) {
        const shown = !data.entries.some(item => item.id === entry.id);
        const previousLeaf = data.leafId;
        if (shown) {
            data.entries.push(entry);
            if (Object.hasOwn(data, "leafId")) data.leafId = entry.id;
            const projectedIds = data.projection?.ids;
            if (Array.isArray(projectedIds) && !projectedIds.includes(entry.id)) projectedIds.push(entry.id);
        }
        void registryOperation("session.appendEntry", {...entry, expect}).then(saved => {
            Object.assign(entry, saved);
        }).catch(error => {
            if (shown) hideEntry(data, entry, previousLeaf);
            // The view of the callback that made the call no longer shows it either.
            if (view !== data) hideEntry(view, entry, expect.parentId);
            // The flushing request may have finished; stderr still shows the loss.
            if (controllers.has(requestId)) reportError(path,"append_entry",error,ctx,update);
            else reportError(path,"append_entry",error,{mode:"print"},()=>{});
        });
    }
}

function appendExtensionEntry(path, fields) {
    requireRuntime();
    // The write happens later, so data that cannot be saved is the caller's error now.
    try { JSON.stringify(fields); }
    catch (error) { throw Error(`Session entry data cannot be saved: ${error.message}`); }
    const context = extensionContext.getStore();
    if (!context?.sessionActions) {
        throw Error("Session entries are unavailable in this extension callback");
    }
    let late = false;
    try { assertActive(context.requestId); }
    catch (error) {
        // A captured `pi` after session replacement or reload stays stale.
        if (staleMessage) throw error;
        late = true;
    }
    const session = context.sessionData;
    // Entries that waited while this request was already running go first.
    if (!late) flushLateEntries(context, session);
    let id;
    do { id = randomBytes(4).toString("hex"); }
    while (session.entries.some(entry => entry.id === id));
    const entry = {...fields,id,parentId:context.ctx.sessionManager.getLeafId(),timestamp:new Date().toISOString()};
    // The SDK returns synchronously. Rust serializes the durable update.
    session.entries.push(entry);
    session.leafId = id;
    // Labels, session names and custom entries extend the leaf without adding messages.
    const projectedIds = session.projection?.ids;
    if (Array.isArray(projectedIds) && !projectedIds.includes(id)) projectedIds.push(id);
    if (late) {
        lateEntries.push({path, entry, view:session, expect:{sessionId:session.header?.id, parentId:entry.parentId}});
        // A running request's result has not been sent while it is in `controllers`,
        // so Rust reads this append before that result. The newest one is the one
        // Rust is waiting on when requests nest (a session switch inside a command).
        const live = [...liveSessionStores].reverse()
            .find(store => store.sessionData && controllers.has(store.requestId));
        if (live) extensionContext.run(live, () => flushLateEntries(live, live.sessionData));
        return entry;
    }
    void registryOperation("session.appendEntry", entry).then(saved => {
        Object.assign(entry, saved);
    }).catch(error => {
        if (!controllers.has(context.requestId)) return;
        session.entries = session.entries.filter(item => item.id !== id);
        if (session.leafId === id) session.leafId = entry.parentId;
        if (Array.isArray(projectedIds)) {
            const index = projectedIds.lastIndexOf(id);
            if (index >= 0) projectedIds.splice(index, 1);
        }
        reportError(path,"append_entry",error,context.ctx,context.update);
    });
    return entry;
}

function registeredToolMap(runtime) {
    const registry = new Map(catalog.builtins.map(tool => [tool.name, tool]));
    for (const [name, tool] of tools) registry.set(name, tool);
    for (const tool of Object.values(runtime.mcpToolInfo ?? {})) {
        if (!tools.has(tool.name)) registry.set(tool.name, tool);
    }
    return registry;
}

function prepareToolLoadout(declared, ctx, update) {
    const active = new Set(declared.map(tool => tool.name));
    const registry = registeredToolMap(requireRuntime());
    for (const tool of declared) if (!registry.has(tool.name)) registry.set(tool.name, tool);
    for (const name of registry.keys()) {
        if (catalog.excluded.has(name) || (catalog.allowed && !catalog.allowed.has(name))) registry.delete(name);
    }
    const getExposure = name => registry.get(name)?.exposure ?? "direct";
    const registered = [...registry.values()];
    const loadout = {
        declared: declared.map(tool => ({...registry.get(tool.name), ...tool})),
        callable: registered.filter(({name}) => {
            const exposure = getExposure(name);
            return exposure === "codemode" || exposure === "deferred" ||
                (exposure === "direct" && active.has(name));
        }),
        registered,
        getExposure,
        getNamespace: name => registry.get(name)?.namespace,
    };
    const descriptions = new Map();
    const hiddenDeclarations = new Set();
    for (const {name} of declared) {
        const tool = tools.get(name);
        if (typeof tool?.prepareLoadout !== "function") continue;
        try {
            const changes = tool.prepareLoadout(loadout);
            for (const [name, description] of Object.entries(changes?.descriptions ?? {})) descriptions.set(name, description);
            for (const name of changes?.hiddenDeclarations ?? []) hiddenDeclarations.add(name);
        } catch (error) {
            reportError(toolSources.get(name)?.path, "prepare_loadout", error, ctx, update);
        }
    }
    return {descriptions:Object.fromEntries(descriptions), hiddenDeclarations:[...hiddenDeclarations]};
}

async function transformContext(event,data,ctx,update) {
    const projection = projectionEntries(data);
    const original = projection.flatMap(entry => entry.messages);
    if (event.head) original.unshift(event.head);
    if (event.patch) original.push(event.patch);
    if (!hooks.get("context")?.length && !hooks.get("context_with_system")?.length) return original;
    let messages;
    try {
        messages = structuredClone(original);
    } catch (error) {
        const freepi = ["free-pi", "free-pi-defense", "free-pi-private"].includes(ctx.model?.provider);
        if (!freepi || (error?.name !== "DataCloneError" && !(error instanceof RangeError))) throw error;
        reportError("<runtime>", "context", "Typo could not copy this transcript for extensions. Skipping context transforms for this request. Use /compact or /new to shorten it.", ctx, update);
        return original;
    }
    const isMessages = value => Array.isArray(value) && value.every(message => typeof message?.role === "string");
    const invalid = "Handler returned messages that are not an array of objects with a string `role`; the previous messages are kept.";
    for (const type of ["context","context_with_system"]) {
        for (const {path,handler} of [...(hooks.get(type) ?? [])]) {
            try {
                if (type === "context") {
                    const visible = messages.filter(message => message.role !== "system");
                    const before = visible.slice();
                    const result = await handler({type,messages:visible},ctx);
                    const next = result?.messages ?? visible;
                    if (!isMessages(next)) { reportError(path,type,invalid,ctx,update); continue; }
                    if (next.length === before.length && next.every((message,i) => message === before[i])) continue;
                    const system = transcriptApi.getCurrentSystemMessage(messages);
                    messages = system ? [system,...next] : next;
                } else {
                    const hadSystem = messages[0]?.role === "system";
                    // The handler gets the list itself and may change it in place.
                    const previous = messages.slice();
                    const result = await handler({type,messages},ctx);
                    const next = result?.messages ?? messages;
                    if (!isMessages(next)) { messages = previous; reportError(path,type,invalid,ctx,update); continue; }
                    messages = next;
                    if (hadSystem && messages[0]?.role !== "system")
                        reportError(path,type,"Handler removed the leading system message; the request has no prompt or initial tool declarations. Keep it at index 0 or replace a dropped prefix with getCurrentSystemMessage().",ctx,update);
                }
            } catch (err) { reportError(path,type,err,ctx,update); }
        }
    }
    return messages;
}

// Pi uses jiti to resolve a source tree before TypeScript has been built.
function resolveSourceImport(specifier, context, next, originalError) {
    if (!context.parentURL?.startsWith("file:") || !/^(?:\.{1,2}\/|\/|file:)/.test(specifier))
        throw originalError;
    const url = new URL(specifier, context.parentURL);
    const base = fileURLToPath(url);
    const extension = path.extname(base);
    const candidates = [];
    if (/^\.[cm]?js$/.test(extension)) {
        candidates.push(base.slice(0,-2) + "ts");
    } else if (!extension || originalError.code === "ERR_UNSUPPORTED_DIR_IMPORT") {
        const extensions = [".js", ".mjs", ".cjs", ".ts", ".mts", ".cts"];
        candidates.push(...extensions.map(ext => base + ext));
        candidates.push(...extensions.map(ext => path.join(base, "index" + ext)));
    }
    for (const file of candidates) {
        if (!statSync(file, {throwIfNoEntry:false})?.isFile()) continue;
        const candidate = pathToFileURL(file);
        candidate.search = url.search;
        candidate.hash = url.hash;
        return next(candidate.href, context);
    }
    throw originalError;
}

function loadTypeScriptSource(url, context) {
    const pathname = new URL(url).pathname;
    const source = stripTypeScriptTypes(readFileSync(new URL(url), "utf8"), {mode:"transform", sourceUrl:url, sourceMap:true});
    let format = "module";
    if (pathname.endsWith(".cts")) format = "commonjs";
    else if (!pathname.endsWith(".mts")) {
        // Ambiguous .ts files follow Node's syntax detection. A CommonJS
        // extension can export its factory through module.exports.
        try {
            require("node:vm").compileFunction(source, ["require", "module", "exports", "__dirname", "__filename"]);
            format = "commonjs";
        } catch (err) {
            if (!(err instanceof SyntaxError)) throw err;
        }
    }
    // Importing CommonJS through the ESM loader can re-read the raw .cts
    // file in Node 24. Load it through the CommonJS hook once so both module
    // systems share its transformed exports and execution cache.
    if (format === "commonjs" && context.conditions.includes("import"))
        createRequire(url)(fileURLToPath(url));
    return {format,source,shortCircuit:true};
}

function installModuleHooks(request, transcriptUrl, tuiUrl) {
    // Pi exposes these package names to extensions through its virtual-module
    // map. The Rust host backs the names it can provide exactly and leaves the
    // in-process agent runtime as a documented TypeScript-only gap.
    // All TUI aliases and the host must see the same negotiated keyboard state.
    const tuiExports = 'export * from ' + JSON.stringify(tuiUrl) + ';';
    const typeboxValueExports = [
        "Assert","Check","Clean","Clone","Convert","Create","Decode","Default","Diff",
        "Encode","Equal","Errors","HasCodec","Hash","Parse","Patch","Pointer","Repair"
    ].map(name => `const __piValue_${name} = exports_value.${name};\nexport { __piValue_${name} as ${name} };`).join("\n");
    const typeboxCompile = `${request.toolValidation}
        // TypeBox compile/code.mjs, adapted from typebox 1.3.27 (MIT).
        function TsIgnore() { return \`// @ts-ignore\`; }
        function Separator() { return \`\`; }
        function ImportSection(build) {
            const context = build.UseUnevaluated() ? [\`import { CheckContext } from "typebox/schema"\`] : [];
            return [...context, \`import { Hashing } from "typebox/system"\`,
                \`import { Format } from "typebox/format"\`, \`import { Guard } from "typebox/guard"\`];
        }
        function ExternalSection(build) {
            const { identifier } = build.External();
            return [Separator(), TsIgnore(), \`let \${identifier} = []\`, Separator(), TsIgnore(),
                \`export function SetExternal(external) { \${identifier} = external.variables }\`];
        }
        function FunctionSection(build) {
            return build.Functions().map(func => [Separator(), TsIgnore(), \`\${func};\`].join("\\n"));
        }
        function ExportSection(build) {
            const body = build.UseUnevaluated()
                ? \`const context = new CheckContext({}, {}); return \${build.Entry()}\`
                : \`return \${build.Entry()}\`;
            return [Separator(), TsIgnore(), \`export function Check(value) { \${body} }\`];
        }
        export function Code(...args) {
            const [context, type] = args.length === 2 ? [args[0], args[1]] : [{}, args[0]];
            const build = Build(context, type);
            const code = [...ImportSection(build), ...ExternalSection(build),
                ...FunctionSection(build), ...ExportSection(build)].join("\\n");
            return { External: build.External(), Code: code };
        }
        export { Compile, Validator };
        export default Compile;
`;
    const typeboxValue = `${request.toolValidation}
export { exports_value as Value };
${typeboxValueExports}
export default exports_value;
`;
    const piAi = `
        import {Type} from "typebox";
        import {normalizeContext} from ${JSON.stringify(transcriptUrl)};
        export {Type};
        export {validateToolCall, validateToolArguments} from ${JSON.stringify(validationUrl)};
        export * from ${JSON.stringify(transcriptUrl)};
        ${request.modelUtils}
        ${request.assistantMessageFrames}
        // The frame helpers are the verbatim upstream encoder and reducer
        // (vendor/pi-ai/assistant-message-frame.mjs, MIT, attribution there).
        export const {AssistantMessageFrameEncoder, reduceAssistantMessageFrames}
            = __PI_ASSISTANT_MESSAGE_FRAMES__;
        export const {createModels, createProvider, ModelsError, InMemoryCredentialStore, InMemoryModelsStore,
            EventStream, AssistantMessageEventStream, createAssistantMessageEventStream, lazyApi, lazyStream,
            envApiKeyAuth,
            findEnvKeys, getEnvApiKey, ANTHROPIC_AUTH_TOKEN_ENV, ANTHROPIC_OAUTH_TOKEN_ENV, ANTHROPIC_API_KEY_ENV,
            ANTHROPIC_FEDERATION_RULE_ID_ENV, ANTHROPIC_ORGANIZATION_ID_ENV, ANTHROPIC_SERVICE_ACCOUNT_ID_ENV,
            ANTHROPIC_IDENTITY_TOKEN_FILE_ENV, ANTHROPIC_WORKSPACE_ID_ENV}
            = globalThis[Symbol.for("typo.builtin-catalog")];
        export function StringEnum(values, options) {
            return Type.Unsafe({type:"string", enum:values,
                ...(options?.description && {description:options.description}),
                ...(options?.default && {default:options.default})});
        }

        // Compat API registry, adapted from Pi 1.0.0 packages/ai/src/compat.ts (MIT).
        // Built-in API factories delegate to the Rust provider stream through the
        // host bridge; registered extension providers run in JavaScript directly.
        const apiProviderRegistry = new Map();
        const builtinApiProviderInstances = new Map();
        function wrapStream(api, stream) {
            return (model, context, options) => {
                if (model.api !== api) throw new Error("Mismatched api: " + model.api + " expected " + api);
                return stream(model, context, options);
            };
        }
        function wrapStreamSimple(api, streamSimple) {
            return (model, context, options) => {
                if (model.api !== api) throw new Error("Mismatched api: " + model.api + " expected " + api);
                return streamSimple(model, context, options);
            };
        }
        export function registerApiProvider(provider, sourceId) {
            apiProviderRegistry.set(provider.api, {provider:{
                api:provider.api,
                stream:wrapStream(provider.api,provider.stream),
                streamSimple:wrapStreamSimple(provider.api,provider.streamSimple)
            },sourceId});
        }
        export function getApiProvider(api) { return apiProviderRegistry.get(api)?.provider; }
        export function getApiProviders() {
            return Array.from(apiProviderRegistry.values(), entry => entry.provider);
        }
        export function unregisterApiProviders(sourceId) {
            for (const [api,entry] of apiProviderRegistry) if (entry.sourceId === sourceId) apiProviderRegistry.delete(api);
        }
        export function resetApiProviders() {
            apiProviderRegistry.clear();
            registerBuiltInApiProviders();
        }
        // Faux provider, adapted from Pi 1.0.0 packages/ai/src/providers/faux.ts (MIT).
        // Public registration, model catalog and JavaScript response factories
        // live here; streaming, usage estimates and the prompt cache run in the
        // Rust production bridge through typo.faux-rpc.
        const fauxRequest = globalThis[Symbol.for("typo.faux-rpc")];
        function requireFauxBridge() {
            if (typeof fauxRequest !== "function")
                throw new Error("typo faux provider bridge is unavailable");
            return fauxRequest;
        }
        function fauxRandomId(prefix) {
            return prefix + ":" + Date.now() + ":" + Math.random().toString(36).slice(2);
        }
        const FAUX_DEFAULT_USAGE = {
            input:0, output:0, cacheRead:0, cacheWrite:0, totalTokens:0,
            cost:{input:0, output:0, cacheRead:0, cacheWrite:0, total:0}
        };
        export function fauxText(text) { return {type:"text", text}; }
        export function fauxThinking(thinking) { return {type:"thinking", thinking}; }
        export function fauxToolCall(name, arguments_, options = {}) {
            return {type:"toolCall", id:options.id ?? fauxRandomId("tool"),
                name, arguments:arguments_};
        }
        export function fauxAssistantMessage(content, options = {}) {
            const blocks = typeof content === "string" ? [fauxText(content)]
                : Array.isArray(content) ? content : [content];
            const message = {
                role:"assistant", content:blocks,
                api:"faux", provider:"faux", model:"faux-1",
                usage:FAUX_DEFAULT_USAGE,
                stopReason:options.stopReason ?? "stop",
                timestamp:options.timestamp ?? Date.now()
            };
            if (options.deferred !== undefined) message.deferred = options.deferred;
            if (options.errorMessage !== undefined) message.errorMessage = options.errorMessage;
            if (options.responseId !== undefined) message.responseId = options.responseId;
            return message;
        }
        function fauxJsonClone(value) {
            return value === undefined ? undefined : JSON.parse(JSON.stringify(value));
        }
        function fauxJsonOptions(options) {
            const out = {};
            if (!options) return out;
            for (const [key, value] of Object.entries(options)) {
                if (key === "signal" || key === "onResponse" || typeof value === "function")
                    continue;
                const text = JSON.stringify(value);
                if (text !== undefined) out[key] = JSON.parse(text);
            }
            return out;
        }
        function fauxModels(options, api, provider) {
            const definitions = Array.isArray(options.models) && options.models.length > 0
                ? options.models
                : [{id:"faux-1", name:"Faux Model", reasoning:false,
                    input:["text","image"],
                    cost:{input:0,output:0,cacheRead:0,cacheWrite:0},
                    contextWindow:128000, maxTokens:16384}];
            return definitions.map(definition => ({
                id:definition.id,
                name:definition.name ?? definition.id,
                api, provider, baseUrl:"http://localhost:0",
                reasoning:definition.reasoning ?? false,
                input:definition.input ?? ["text","image"],
                inputLimits:definition.inputLimits,
                cost:definition.cost ?? {input:0,output:0,cacheRead:0,cacheWrite:0},
                contextWindow:definition.contextWindow ?? 128000,
                maxTokens:definition.maxTokens ?? 16384
            }));
        }
        function fauxErrorMessage(error, api, provider, modelId) {
            return {
                role:"assistant", content:[], api, provider, model:modelId,
                usage:FAUX_DEFAULT_USAGE, stopReason:"error",
                errorMessage:error instanceof Error ? error.message : String(error),
                timestamp:Date.now()
            };
        }
        function fauxUtf16Text(units) {
            let text = "";
            for (let index = 0; index < units.length; index += 4096)
                text += String.fromCharCode.apply(null, units.slice(index, index + 4096));
            return text;
        }
        // Rust cannot encode a lone UTF-16 surrogate in JSON. It sends those
        // code units as a marker so a chunk that splits an emoji still arrives
        // as the exact JavaScript string Pi produces.
        function fauxDecodeValue(value) {
            if (Array.isArray(value)) {
                for (let index = 0; index < value.length; index++) value[index] = fauxDecodeValue(value[index]);
                return value;
            }
            if (value && typeof value === "object") {
                const keys = Object.keys(value);
                if (keys.length === 1 && keys[0] === "$piFauxUtf16" && Array.isArray(value.$piFauxUtf16))
                    return fauxUtf16Text(value.$piFauxUtf16);
                for (const key of keys) value[key] = fauxDecodeValue(value[key]);
            }
            return value;
        }
        function fauxDecodeReply(reply) {
            if (reply && reply.event !== undefined) reply.event = fauxDecodeValue(reply.event);
            if (reply && reply.message !== undefined) reply.message = fauxDecodeValue(reply.message);
            return reply;
        }
        // Unregistering an API leaves captured streams usable. Release the native
        // prompt cache once no JavaScript callback can reach that core.
        const fauxCoreCleanup = new FinalizationRegistry(registration => {
            fauxRequest?.({op:"unregister", registration}).catch(() => {});
        });
        let fauxCoreSequence = 0;
        function createFauxRuntime(options) {
            const api = options.api ?? fauxRandomId("faux");
            const provider = options.provider ?? "faux";
            const models = fauxModels(options, api, provider);
            const state = {callCount:0, deferredFetchCount:0, cancelledDeferred:[]};
            const registration = "faux-core-" + (++fauxCoreSequence);
            const send = request => requireFauxBridge()(request);
            fauxCoreCleanup.register(send, registration);
            let pendingResponses = [];
            const deferredResponses = new Map();
            // Pi clamps the configured token size once, then draws one size per
            // chunk from Math.random. Drawing here keeps a stubbed Math.random
            // deterministic and comparable with the official provider.
            const minTokenSize = Math.max(1, Math.min(
                options.tokenSize?.min ?? 3, options.tokenSize?.max ?? 5));
            const maxTokenSize = Math.max(minTokenSize, options.tokenSize?.max ?? 5);

            // splitStringByTokenSize draws a token size, takes four UTF-16
            // units per token and lets JS slice truncate. Send the resulting
            // per-chunk character counts so Rust performs the same slicing,
            // including for fractional token sizes.
            const chunkPlan = block => {
                const text = block.type === "thinking" ? block.thinking
                    : block.type === "text" ? block.text : JSON.stringify(block.arguments);
                const sizes = [];
                for (let index = 0; index < text.length;) {
                    const size = minTokenSize + Math.floor(Math.random() * (maxTokenSize - minTokenSize + 1));
                    const end = index + Math.max(1, size * 4);
                    sizes.push(Math.min(Math.trunc(end), text.length) - Math.trunc(index));
                    index = end;
                }
                return sizes;
            };

            // The public queue is JavaScript-owned: shift/reserve before
            // returning the event stream so callers see callCount and pending
            // count advance synchronously, exactly like Pi.
            const getModel = requestedModelId => requestedModelId
                ? models.find(candidate => candidate.id === requestedModelId)
                : models[0];
            const resolveResponse = async (step, context, streamOptions, requestModel) =>
                typeof step === "function"
                    ? await step(context, streamOptions, state, requestModel)
                    : step;

            // Pi's streamWithDeltas pushes a {...partial} copy for every event.
            // The spread copies the partial object but not its content array, its
            // block objects or usage, so retained snapshots share them and
            // mutate as the producer advances. Rebuild that aliasing here rather
            // than forwarding independent JSON snapshots from Rust.
            const wrapEvent = (event, message, partial) => {
                const index = event.contentIndex;
                switch (event.type) {
                    case "start":
                        event.partial = {...partial};
                        break;
                    case "text_start":
                    case "thinking_start":
                    case "toolcall_start": {
                        const block = message.content[index];
                        const header = block.type === "thinking" ? {type:"thinking", thinking:""}
                            : block.type === "toolCall" ? {type:"toolCall", id:block.id,
                                name:block.name, arguments:{}}
                            : {type:"text", text:""};
                        partial.content = [...partial.content, header];
                        event.partial = {...partial};
                        break;
                    }
                    case "text_delta":
                    case "thinking_delta": {
                        const header = partial.content[index];
                        const key = event.type === "text_delta" ? "text" : "thinking";
                        header[key] += event.delta;
                        event.partial = {...partial};
                        break;
                    }
                    case "toolcall_delta":
                        event.partial = {...partial};
                        break;
                    case "text_end":
                    case "thinking_end":
                        event.partial = {...partial};
                        break;
                    case "toolcall_end": {
                        const block = message.content[index];
                        partial.content[index].arguments = block.arguments;
                        event.toolCall = block;
                        event.partial = {...partial};
                        break;
                    }
                    case "done":
                        event.reason = message.stopReason;
                        event.message = message;
                        break;
                    case "error":
                        if (event.cancelledBySignal) {
                            delete event.cancelledBySignal;
                            // createAbortedMessage(partial).
                            event.error = {...partial, stopReason:"aborted",
                                errorMessage:"Request was aborted", timestamp:event.error.timestamp};
                        } else if (message.stopReason === "error" || message.stopReason === "aborted") {
                            // An explicit error/aborted message is pushed as-is.
                            event.error = message;
                        }
                        // A missing stop reason throws after streaming; Rust
                        // supplies that fresh terminal error message.
                        break;
                }
                return event;
            };

            const runStream = async (outer, kind, fields, requestModel, context, streamOptions, signal) => {
                const reply = fauxDecodeReply(await send({
                    op:"start", registration, kind,
                    model:fauxJsonClone(requestModel),
                    context:fauxJsonClone(context),
                    options:fauxJsonOptions(streamOptions),
                    ...fields
                }));
                if (reply.error) throw Error(reply.error);
                const seq = reply.seq;
                const message = reply.message;
                // Pi returns the same handle object on every pending fetch and
                // on the finalized message; Rust only carries a JSON clone.
                if (kind === "deferred" && fields.handle && message) message.deferred = fields.handle;
                const partial = message
                    ? {...message, content:[], stopReason:"pending"}
                    : undefined;
                let terminal;
                let chunks;
                // Abort must reach Rust while a paced chunk is in flight.
                const onAbort = () => { send({op:"abort", seq}).catch(() => {}); };
                signal?.addEventListener("abort", onAbort, {once:true});
                try {
                    for (;;) {
                        if (signal?.aborted) await send({op:"abort", seq}).catch(() => {});
                        const next = await send({op:"next", seq, chunks});
                        chunks = undefined;
                        if (next.error) throw Error(next.error);
                        if (next.done) break;
                        const event = fauxDecodeValue(next.event);
                        if (partial) wrapEvent(event, message, partial);
                        outer.push(event);
                        if (event.type.endsWith("_start")) {
                            chunks = chunkPlan(message.content[event.contentIndex]);
                        }
                        if (event.type === "done" || event.type === "error") {
                            terminal = event;
                            break;
                        }
                    }
                } finally {
                    signal?.removeEventListener("abort", onAbort);
                    send({op:"release", seq}).catch(() => {});
                }
                if (terminal) outer.end(terminal.type === "done" ? terminal.message : terminal.error);
                else outer.end();
                return message;
            };

            const stream = (requestModel, context, streamOptions) => {
                const outer = createAssistantMessageEventStream();
                const step = pendingResponses.shift();
                state.callCount++;
                queueMicrotask(async () => {
                    try {
                        await streamOptions?.onResponse?.({status:200, headers:{}}, requestModel);
                        if (!step) {
                            await runStream(outer, "exhausted", {}, requestModel, context,
                                streamOptions, streamOptions?.signal);
                            return;
                        }
                        if (streamOptions?.deferred) {
                            const handle = {
                                provider:requestModel.provider,
                                modelId:requestModel.id,
                                api:requestModel.api,
                                id:fauxRandomId("deferred"),
                                ...(options.deferred?.pollAfterMs !== undefined
                                    ? {pollAfterMs:options.deferred.pollAfterMs} : {})
                            };
                            deferredResponses.set(handle.id, {
                                handle, step, context, options:streamOptions, model:requestModel,
                                pendingFetches:Math.max(0, Math.floor(options.deferred?.pendingFetches ?? 0)),
                                cancelled:false
                            });
                            await runStream(outer, "deferred", {handle}, requestModel, context,
                                streamOptions, streamOptions.signal);
                            return;
                        }
                        let message;
                        try {
                            message = await resolveResponse(step, context, streamOptions, requestModel);
                        } catch (error) {
                            await runStream(outer, "factory_error", {
                                messageText:error instanceof Error ? error.message : String(error)
                            }, requestModel, context, streamOptions, streamOptions?.signal);
                            return;
                        }
                        await runStream(outer, "message", {message:fauxJsonClone(message)},
                            requestModel, context, streamOptions, streamOptions?.signal);
                    } catch (error) {
                        const message = fauxErrorMessage(error, api, provider, requestModel?.id);
                        outer.push({type:"error", reason:"error", error:message});
                        outer.end(message);
                    }
                });
                return outer;
            };

            const streamSimple = (requestModel, context, streamOptions) =>
                stream(requestModel, context, streamOptions);

            const fetchDeferred = (requestModel, handle, fetchOptions) => {
                const outer = createAssistantMessageEventStream();
                state.deferredFetchCount++;
                queueMicrotask(async () => {
                    try {
                        await fetchOptions?.onResponse?.({status:200, headers:{}}, requestModel);
                        const entry = deferredResponses.get(handle.id);
                        if (!entry || entry.handle.provider !== handle.provider
                            || entry.handle.modelId !== handle.modelId
                            || entry.handle.api !== handle.api)
                            throw Error("Unknown faux deferred response: " + handle.id);
                        if (entry.cancelled)
                            throw Error("Faux deferred response was cancelled: " + handle.id);
                        if (entry.pendingFetches > 0) {
                            entry.pendingFetches--;
                            await runStream(outer, "deferred", {handle:entry.handle}, requestModel,
                                entry.context, entry.options, fetchOptions?.signal);
                            return;
                        }
                        if (!entry.final) {
                            const {
                                deferred:_deferred,
                                signal:_submissionSignal,
                                onResponse:_submissionOnResponse,
                                ...submissionOptions
                            } = entry.options ?? {};
                            let resolved;
                            try {
                                resolved = await resolveResponse(
                                    entry.step, entry.context, submissionOptions, entry.model);
                            } catch (error) {
                                entry.final = await runStream(outer, "factory_error_stream", {
                                    messageText:error instanceof Error ? error.message : String(error)
                                }, entry.model, entry.context, submissionOptions, fetchOptions?.signal);
                                return;
                            }
                            entry.final = await runStream(outer, "message",
                                {message:fauxJsonClone(resolved)}, entry.model, entry.context,
                                submissionOptions, fetchOptions?.signal);
                            return;
                        }
                        await runStream(outer, "message",
                            {message:fauxJsonClone(entry.final), estimate:false},
                            requestModel, entry.context, entry.options, fetchOptions?.signal);
                    } catch (error) {
                        const message = fauxErrorMessage(error, api, provider, requestModel?.id);
                        outer.push({type:"error", reason:"error", error:message});
                        outer.end(message);
                    }
                });
                return outer;
            };

            const cancelDeferred = async (requestModel, handle, cancelOptions) => {
                state.cancelledDeferred.push(structuredClone(handle));
                const entry = deferredResponses.get(handle.id);
                if (entry) entry.cancelled = true;
                await cancelOptions?.onResponse?.({status:200, headers:{}}, requestModel);
            };

            const core = {
                api, provider, models, stream, streamSimple, fetchDeferred, cancelDeferred,
                getModel, state,
                setResponses(responses) { pendingResponses = [...responses]; },
                appendResponses(responses) { pendingResponses.push(...responses); },
                getPendingResponseCount() { return pendingResponses.length; }
            };
            // Give Rust the provider configuration needed for chunking, usage
            // and pacing. Registration identity, not api, owns this state.
            send({op:"register", registration, api, options:fauxJsonClone(options)}).catch(() => {});
            return {core, registration};
        }
        export function createFauxCore(options) {
            return createFauxRuntime(options).core;
        }
        export function fauxProvider(options = {}) {
            const core = createFauxCore(options);
            // Mirrors createProvider() for a single-api provider: one implementation
            // handles every model passed to the provider.
            const provider = {
                id:core.provider,
                name:core.provider,
                baseUrl:undefined,
                headers:undefined,
                auth:{apiKey:{name:"Faux", resolve:async () => ({auth:{}})}},
                getModels:() => core.models.filter(model => (model.type ?? "chat") === "chat"),
                getAllModels:() => core.models,
                refreshModels:undefined,
                filterModels:undefined,
                filterAllModels:undefined,
                stream:core.stream,
                streamSimple:core.streamSimple,
                fetchDeferred:core.fetchDeferred,
                cancelDeferred:core.cancelDeferred
            };
            return {
                provider,
                api:core.api,
                models:core.models,
                getModel:core.getModel,
                state:core.state,
                setResponses:core.setResponses,
                appendResponses:core.appendResponses,
                getPendingResponseCount:core.getPendingResponseCount
            };
        }
        export function registerFauxProvider(options = {}) {
            const {core} = createFauxRuntime(options);
            const sourceId = "faux-provider-" + Math.random().toString(36).slice(2, 10);
            registerApiProvider({api:core.api, stream:core.stream, streamSimple:core.streamSimple}, sourceId);
            return {
                api:core.api,
                models:core.models,
                getModel:core.getModel,
                state:core.state,
                setResponses:core.setResponses,
                appendResponses:core.appendResponses,
                getPendingResponseCount:core.getPendingResponseCount,
                unregister() {
                    unregisterApiProviders(sourceId);
                    // Pi's unregister only removes the api-map entry. The core
                    // closure (and its prompt cache) stays alive for any
                    // captured stream or factory, so Rust keeps this
                    // registration's provider state too. Per-stream records are
                    // released when each stream ends.
                }
            };
        }
        function resolveApiProvider(api) {
            const provider = getApiProvider(api);
            if (!provider) throw new Error("No API provider registered for api: " + api);
            return provider;
        }
        const imagesApiProviders = new Map();
        export function registerImagesApiProvider({api, generateImages}, sourceId) {
            const provider = {api, generateImages:(model, context, options) => {
                if (model.api !== api) throw Error("Mismatched api: " + model.api + " expected " + api);
                return generateImages(model, context, options);
            }};
            imagesApiProviders.set(api, {provider, sourceId});
        }
        export function getImagesApiProvider(api) { return imagesApiProviders.get(api)?.provider; }
        export async function generateImages(model, context, options) {
            const provider = getImagesApiProvider(model.api);
            if (!provider) throw Error("No API provider registered for api: " + model.api);
            return provider.generateImages(model, context, options);
        }
        export async function generateImagesOpenRouter(model, context, options) {
            const timestamp = Date.now();
            try {
                return await globalThis[Symbol.for("typo.registry-operation")]("models.generateImages", model, context, options);
            } catch (error) {
                return {api:model.api, provider:model.provider, model:model.id, output:[], timestamp,
                    stopReason:options?.signal?.aborted ? "aborted" : "error",
                    errorMessage:error instanceof Error ? error.message : String(error)};
            }
        }
        export function registerBuiltInImagesApiProviders() {
            registerImagesApiProvider({api:"openrouter-images", generateImages:generateImagesOpenRouter});
        }
        registerBuiltInImagesApiProviders();
        const hostRegistryChat = globalThis[Symbol.for("typo.registry-chat")];
        function hostStream(simple, model, context, options) {
            if (typeof hostRegistryChat !== "function")
                throw new Error("typo provider streaming is only available inside the extension host");
            return hostRegistryChat(simple ? "models.streamSimple" : "models.stream", model, context, options, true);
        }
        function builtinApi(api) {
            return {
                api,
                stream:(model,context,options) => hostStream(false,model,context,options),
                streamSimple:(model,context,options) => hostStream(true,model,context,options)
            };
        }
        let bedrockModule;
        export function setBedrockProviderModule(module) { bedrockModule = module; }
        export const anthropicMessagesApi = () => builtinApi("anthropic-messages");
        export const azureOpenAIResponsesApi = () => builtinApi("azure-openai-responses");
        export const googleGenerativeAIApi = () => builtinApi("google-generative-ai");
        export const googleVertexApi = () => builtinApi("google-vertex");
        export const mistralConversationsApi = () => builtinApi("mistral-conversations");
        export const openAICodexResponsesApi = () => builtinApi("openai-codex-responses");
        export const openAICompletionsApi = () => builtinApi("openai-completions");
        export const openAIResponsesApi = () => builtinApi("openai-responses");
        export const piMessagesApi = () => builtinApi("pi-messages");
        export const bedrockConverseStreamApi = () => bedrockModule ?? builtinApi("bedrock-converse-stream");
        const BUILTIN_APIS = [
            ["anthropic-messages",anthropicMessagesApi()],
            ["openai-completions",openAICompletionsApi()],
            ["openai-responses",openAIResponsesApi()],
            ["openai-codex-responses",openAICodexResponsesApi()],
            ["azure-openai-responses",azureOpenAIResponsesApi()],
            ["google-generative-ai",googleGenerativeAIApi()],
            ["google-vertex",googleVertexApi()],
            ["mistral-conversations",mistralConversationsApi()],
            ["bedrock-converse-stream",bedrockConverseStreamApi()],
            ["pi-messages",piMessagesApi()]
        ];
        export function registerBuiltInApiProviders() {
            for (const [api, streams] of BUILTIN_APIS) {
                if (getApiProvider(api)) continue;
                registerApiProvider(streams);
                builtinApiProviderInstances.set(api, getApiProvider(api));
            }
        }
        registerBuiltInApiProviders();
        const anthropicStreams = anthropicMessagesApi();
        const azureOpenAIResponsesStreams = azureOpenAIResponsesApi();
        const googleGenerativeAIStreams = googleGenerativeAIApi();
        const googleVertexStreams = googleVertexApi();
        const mistralConversationsStreams = mistralConversationsApi();
        const openAICodexResponsesStreams = openAICodexResponsesApi();
        const openAICompletionsStreams = openAICompletionsApi();
        const openAIResponsesStreams = openAIResponsesApi();
        export const streamAnthropic = anthropicStreams.stream;
        export const streamSimpleAnthropic = anthropicStreams.streamSimple;
        export const streamAzureOpenAIResponses = azureOpenAIResponsesStreams.stream;
        export const streamSimpleAzureOpenAIResponses = azureOpenAIResponsesStreams.streamSimple;
        export const streamGoogle = googleGenerativeAIStreams.stream;
        export const streamSimpleGoogle = googleGenerativeAIStreams.streamSimple;
        export const streamGoogleVertex = googleVertexStreams.stream;
        export const streamSimpleGoogleVertex = googleVertexStreams.streamSimple;
        export const streamMistral = mistralConversationsStreams.stream;
        export const streamSimpleMistral = mistralConversationsStreams.streamSimple;
        export const streamOpenAICodexResponses = openAICodexResponsesStreams.stream;
        export const streamSimpleOpenAICodexResponses = openAICodexResponsesStreams.streamSimple;
        export const streamOpenAICompletions = openAICompletionsStreams.stream;
        export const streamSimpleOpenAICompletions = openAICompletionsStreams.streamSimple;
        export const streamOpenAIResponses = openAIResponsesStreams.stream;
        export const streamSimpleOpenAIResponses = openAIResponsesStreams.streamSimple;
        let compatModels;
        function compatStream(method, model, context, options) {
            const provider = resolveApiProvider(model.api);
            const transcript = normalizeContext(context);
            const hasKey = typeof options?.apiKey === "string" && options.apiKey.trim().length > 0;
            if (model.provider.startsWith("cloudflare-") && provider === builtinApiProviderInstances.get(model.api)
                    && !hasKey && typeof options?.headers?.["cf-aig-authorization"] !== "string") {
                const catalog = globalThis[Symbol.for("typo.builtin-catalog")];
                if (catalog.builtinModelsOfType("chat", model.provider).some(item => item.api === model.api)) {
                    compatModels ??= catalog.builtinModels();
                    return compatModels[method](model, transcript, options);
                }
            }
            const key = hasKey ? undefined : getEnvApiKey(model.provider, options?.env);
            return provider[method](model, transcript, key && key !== "<authenticated>" ? {...options, apiKey:key} : options);
        }
        export function stream(model, context, options) {
            return compatStream("stream", model, context, options);
        }
        export function streamSimple(model, context, options) {
            return compatStream("streamSimple", model, context, options);
        }
        export async function complete(model, context, options) {
            return stream(model, context, options).result();
        }
        export async function completeSimple(model, context, options) {
            return streamSimple(model, context, options).result();
        }
        export {
            getBuiltinModel as getModel,
            getBuiltinModels as getModels,
            getBuiltinProviders as getProviders,
        } from "@earendil-works/pi-ai/providers/all";
    `;
    const providersAll = `
        // The pinned built-in package catalog, independent of the runtime model
        // registry: extension providers and virtual models never appear here.
        const builtin = globalThis[Symbol.for("typo.builtin-catalog")];
        const requireBuiltin = () => {
            if (!builtin) throw new Error("built-in package catalog is unavailable");
            return builtin;
        };
        export const getBuiltinModel = (provider,id) => builtin?.builtinModel("chat",provider,id);
        export const getBuiltinImageModel = (provider,id) => builtin?.builtinModel("image",provider,id);
        export const getBuiltinClassifierModel = (provider,id) => builtin?.builtinModel("classifier",provider,id);
        export const getBuiltinProviders = () => builtin?.builtinProviderIds() ?? [];
        export const getBuiltinModels = provider => requireBuiltin().builtinModelsOfType("chat",provider);
        export const getBuiltinImageModels = provider => requireBuiltin().builtinModelsOfType("image",provider);
        export const getBuiltinClassifierModels = provider => requireBuiltin().builtinModelsOfType("classifier",provider);
        export const getAllBuiltinModels = provider => requireBuiltin().allBuiltinModels(provider);
        export const getBuiltinModelDataGeneratedAt = () => 1790880788962;
        export const builtinProviders = () => requireBuiltin().builtinProviders();
        export const builtinModels = options => requireBuiltin().builtinModels(options);
        export const radiusProvider = options => requireBuiltin().radiusProvider(options);
    `;
    // Pi 1.0.0 publishes these three accessors on the package subpath rather
    // than the root entrypoint (packages/ai/src/api/openai-codex-responses.ts).
    // The transport is native, so the counters live in Rust and the host keeps
    // the last snapshot; the stream pair is the same compat facade the root
    // entrypoint exports.
    const codexResponsesApi = `
        const debug = globalThis[Symbol.for("typo.codex-websocket-debug")];
        export {
            streamOpenAICodexResponses as stream,
            streamSimpleOpenAICodexResponses as streamSimple,
        } from "@earendil-works/pi-ai/compat";
        export function getOpenAICodexWebSocketDebugStats(sessionId) {
            return debug?.get(sessionId);
        }
        export function resetOpenAICodexWebSocketDebugStats(sessionId) {
            debug?.reset(sessionId);
        }
        export function closeOpenAICodexWebSocketSessions(sessionId) {
            debug?.close(sessionId);
        }
    `;
    const modules = new Map([
        ["typebox", request.typebox],
        ["typebox/compile", typeboxCompile],
        ["typebox/value", typeboxValue],
        ["@sinclair/typebox", request.typebox],
        ["@sinclair/typebox/compile", typeboxCompile],
        ["@sinclair/typebox/value", typeboxValue],
        ["@mariozechner/pi-tui", tuiExports],
        ["@earendil-works/pi-tui", tuiExports],
        ["@earendil-works/pi-agent-core", request.agentCore],
        ["@mariozechner/pi-agent-core", `export * from "@earendil-works/pi-agent-core";`],
        ["typo:footer-component", request.footerComponent],
        ["@earendil-works/pi-coding-agent", `
            import {spawn as clipboardSpawn} from "node:child_process";
            import {Box as TuiBox, Markdown as TuiMarkdown, Text as TuiText} from "@earendil-works/pi-tui";
            export {FooterComponent} from "typo:footer-component";
            export const {Theme,theme}=globalThis[Symbol.for("typo.extension-themes")];
            export const {CustomEditor}=globalThis[Symbol.for("typo.editor-components")];
            const coreApi=globalThis[Symbol.for("typo.core-api")];
            const packageManager=globalThis[Symbol.for("typo.package-manager")];
            const resourceLoader=globalThis[Symbol.for("typo.resource-loader")];
            export const DefaultPackageManager=packageManager.DefaultPackageManager;
            export const {
                DefaultResourceLoader, ExtensionRunner,
                loadProjectContextFiles, loadExtensionFromFactory, loadExtensions, loadExtensionsCached,
                clearExtensionCache, createEventBus, createExtensionRuntime,
                createSourceInfo, createSyntheticSourceInfo, getSyntheticPathSource, isSyntheticPath,
            }=resourceLoader;
            export const {
                VERSION, DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES, GREP_MAX_LINE_LENGTH,
                formatSize, truncateHead, truncateTail, truncateLine,
                withFileMutationQueue, convertToLlm, serializeConversation, readStoredCredential,
                bashExecutionToText, BorderedLoader,
                createBashTool, createCodingTools, createEditTool, createFindTool,
                createGrepTool, createLsTool, createPowerShellTool, createReadOnlyTools,
                createReadTool, createWriteTool,
                createBashToolDefinition, createEditToolDefinition, createFindToolDefinition,
                createGrepToolDefinition, createLsToolDefinition, createPowerShellToolDefinition,
                createReadToolDefinition, createWriteToolDefinition,
                createCodingToolDefinitions, createReadOnlyToolDefinitions,
                createAllTools, createAllToolDefinitions, createToolForName,
                createLocalBashOperations, createLocalPowerShellOperations,
                wrapToolDefinition, wrapToolDefinitions, createToolDefinitionFromAgentTool,
                getLatestCompactionEntry, sessionEntryToContextMessages,
                buildContextEntries, buildSessionProjection, buildSessionContext,
                SettingsManager, SessionManager,
            }=coreApi;
            export const createTool=(name,cwd,options)=>coreApi.createToolForName(name,cwd,options);
            export const getMarkdownTheme=()=>({
                heading:text=>theme.fg("mdHeading",text), link:text=>theme.fg("mdLink",text),
                linkUrl:text=>theme.fg("mdLinkUrl",text), code:text=>theme.fg("mdCode",text),
                codeBlock:text=>theme.fg("mdCodeBlock",text), codeBlockBorder:text=>theme.fg("mdCodeBlockBorder",text),
                quote:text=>theme.fg("mdQuote",text), quoteBorder:text=>theme.fg("mdQuoteBorder",text),
                hr:text=>theme.fg("mdHr",text), listBullet:text=>theme.fg("mdListBullet",text),
                bold:text=>theme.bold(text), italic:text=>theme.italic(text),
                underline:text=>theme.underline(text), strikethrough:text=>theme.strikethrough(text),
                highlightCode:(code,lang)=>code.split("\\n").map(line=>theme.fg("mdCodeBlock",line))
            });
            export const getSettingsListTheme=()=>({
                label:(text,selected)=>selected?theme.fg("accent",text):text,
                value:(text,selected)=>selected?theme.fg("accent",text):theme.fg("muted",text),
                description:text=>theme.fg("dim",text), cursor:theme.fg("accent","→ "),
                hint:text=>theme.fg("dim",text)
            });
            export const getSelectListTheme=()=>({
                selectedPrefix:text=>theme.fg("accent",text), selectedText:text=>theme.fg("accent",text),
                description:text=>theme.fg("muted",text), scrollInfo:text=>theme.fg("muted",text),
                noMatch:text=>theme.fg("muted",text)
            });
            export const getEditorTheme=()=>({borderColor:text=>theme.fg("borderMuted",text),selectList:getSelectListTheme()});
            export const CONFIG_DIR_NAME = ".pi";
            export const getAgentDir = () => ${JSON.stringify(request.agentDir)};
            export class DynamicBorder {
                constructor(color = text => theme.fg("border", text)) { this.color = color; }
                invalidate() {}
                render(width) { return [this.color("─".repeat(Math.max(1, width)))]; }
            }
            const formatKeyText = (key, capitalize = false) => key.split("/").map(chord =>
                chord.split("+").map(part => {
                    const label = process.platform === "darwin" && part.toLowerCase() === "alt" ? "option" : part;
                    return capitalize ? label.charAt(0).toUpperCase() + label.slice(1) : label;
                }).join("+")).join("/");
            const boundKeys = action => globalThis[Symbol.for("typo.select-keybindings")].getKeys(action).join("/");
            export const keyText = action => formatKeyText(boundKeys(action));
            export const keyDisplayText = action => formatKeyText(boundKeys(action), true);
            export const keyHint = (action, description) => theme.fg("dim", keyText(action)) + theme.fg("muted", " " + description);
            export const rawKeyHint = (key, description) => theme.fg("dim", formatKeyText(key)) + theme.fg("muted", " " + description);
            export const defineTool = definition => definition;
            export const isToolCallEventType = (name, event) => name === event.toolName;
            export const isBashToolResult = e => e.toolName === "bash";
            export const isPowerShellToolResult = e => e.toolName === "powershell";
            export const isEditToolResult = e => e.toolName === "edit";
            export const isReadToolResult = e => e.toolName === "read";
            export const isWriteToolResult = e => e.toolName === "write";
            export const isFindToolResult = e => e.toolName === "find";
            export const isGrepToolResult = e => e.toolName === "grep";
            export const isLsToolResult = e => e.toolName === "ls";
            export function parseSkillBlock(text) {
                const match = text.match(/^<skill name="([^"]+)" location="([^"]+)">\\n([\\s\\S]*?)\\n<\\/skill>(?:\\n\\n([\\s\\S]+))?$/);
                if (!match) return null;
                return {name:match[1],location:match[2],content:match[3],userMessage:match[4]?.trim()||undefined};
            }
            // ponytail: platform commands only, no OSC 52 (host stdout is the protocol pipe); route through Rust crate::clipboard::copy if extensions need SSH/Mosh clipboard
            const clipboardCommand = (command, args, text) => new Promise(resolve => {
                const child = clipboardSpawn(command, args, {stdio:["pipe","ignore","ignore"]});
                let wrote = true;
                const settle = ok => { clearTimeout(timer); resolve(ok); };
                const timer = setTimeout(() => { child.kill("SIGKILL"); settle(false); }, 5000);
                child.once("error", () => settle(false));
                child.once("close", code => settle(code === 0 && wrote));
                child.stdin.once("error", () => { wrote = false; });
                child.stdin.end(text);
            });
            // Absolute paths: Node on Windows looks for a bare command name in the working directory (the project) first.
            const windowsTool = tail => (process.env.SystemRoot || "C:\\\\Windows") + "\\\\System32\\\\" + tail;
            // Same command as crate::clipboard::copy. Base64 on stdin because clip.exe and PowerShell decode piped bytes with the console code page.
            const powershellArgs = ["-NoProfile", "-NonInteractive", "-Command",
                "Set-Clipboard -Value ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([Console]::In.ReadToEnd())))"];
            export async function copyToClipboard(text) {
                const commands = [];
                const base64 = Buffer.from(text).toString("base64");
                if (process.platform === "darwin") {
                    commands.push(["pbcopy", []]);
                } else if (process.platform === "win32") {
                    commands.push([windowsTool("WindowsPowerShell\\\\v1.0\\\\powershell.exe"), powershellArgs, base64]);
                    commands.push([windowsTool("clip.exe"), []]);
                } else {
                    if (process.env.TERMUX_VERSION) commands.push(["termux-clipboard-set", []]);
                    if (process.env.WAYLAND_DISPLAY) commands.push(["wl-copy", []]);
                    if (process.env.DISPLAY) {
                        commands.push(["xclip", ["-selection", "clipboard"]]);
                        commands.push(["xsel", ["--clipboard", "--input"]]);
                    }
                    if (process.env.WSL_DISTRO_NAME) commands.push(["powershell.exe", powershellArgs, base64]);
                }
                for (const [command, args, input = text] of commands) {
                    if (await clipboardCommand(command, args, input)) return;
                }
                if (process.platform !== "darwin" && process.platform !== "win32") {
                    if (process.env.TERMUX_VERSION) throw new Error("Clipboard unavailable: install the Termux:API app and \`termux-api\` package");
                    if (process.env.WAYLAND_DISPLAY) throw new Error("Clipboard unavailable: install \`wl-clipboard\` (\`wl-copy\`) or check Wayland access");
                    if (process.env.DISPLAY) throw new Error("Clipboard unavailable: install \`xclip\` or \`xsel\`, or check X11 access");
                }
                throw new Error("Clipboard unavailable");
            }
            // ponytail: built on typo's Box/Markdown, so no click-to-expand (typo's pi-tui has no MouseRegion), no OSC 133 zone marks, and UserMessageComponent ignores Pi's fourth markdownTransformers argument; add them if an extension needs one
            const tinted = (component, color) => ({
                render: width => {
                    // Markdown spans such as inline code end with a foreground reset; reopen the message color after each.
                    const [open] = theme.fg(color, "\\x00").split("\\x00");
                    return component.render(width).map(line => theme.fg(color, line.replaceAll("\\x1b[39m", "\\x1b[39m" + open)));
                },
                invalidate() { component.invalidate?.(); },
            });
            export class UserMessageComponent extends TuiBox {
                constructor(text, markdownTheme = getMarkdownTheme(), outputPad = 1) {
                    super(outputPad, 1, line => theme.bg("userMessageBg", line));
                    this.text = text;
                    this.markdownTheme = markdownTheme;
                    this.addChild(tinted(new TuiMarkdown(text, 0, 0, markdownTheme), "userMessageText"));
                }
                setOutputPad(padding) { this.paddingX = padding; }
                render(width) { return this.text.trim() ? super.render(width) : []; }
            }
            export class SkillInvocationMessageComponent extends TuiBox {
                expanded = false;
                constructor(skillBlock, markdownTheme = getMarkdownTheme()) {
                    super(1, 1, line => theme.bg("customMessageBg", line));
                    this.skillBlock = skillBlock;
                    this.markdownTheme = markdownTheme;
                    this.updateDisplay();
                }
                setExpanded(expanded) { this.expanded = expanded; this.updateDisplay(); }
                invalidate() { super.invalidate(); this.updateDisplay(); }
                updateDisplay() {
                    this.clear();
                    const label = theme.fg("customMessageLabel", "\\x1b[1m[skill]\\x1b[22m");
                    if (this.expanded) {
                        this.addChild(new TuiText(label, 0, 0));
                        this.addChild(tinted(new TuiMarkdown("**" + this.skillBlock.name + "**\\n\\n" + this.skillBlock.content, 0, 0, this.markdownTheme), "customMessageText"));
                    } else {
                        this.addChild(new TuiText(label + " " + theme.fg("customMessageText", this.skillBlock.name)
                            + theme.fg("dim", " (" + keyText("app.tools.expand") + " to expand)"), 0, 0));
                    }
                }
            }
        `],
        ["@mariozechner/pi-coding-agent", `
            export * from "@earendil-works/pi-coding-agent";
        `],
        ["@earendil-works/pi-ai", `export * from "@earendil-works/pi-ai/compat";`],
        ["@earendil-works/pi-ai/compat", piAi],
        ["@mariozechner/pi-ai", `export * from "@earendil-works/pi-ai/compat";`],
        ["@mariozechner/pi-ai/compat", `export * from "@earendil-works/pi-ai/compat";`],
        ["@earendil-works/pi-ai/api/llama-cpp-classify",
            `export const {answerFromProbabilities, classify, labelProbabilities,
                llamaServerRoot, peakConfidence, renderQuestion}
                = globalThis[Symbol.for("typo.llama-classify")];`],
        ["@mariozechner/pi-ai/api/llama-cpp-classify",
            `export * from "@earendil-works/pi-ai/api/llama-cpp-classify";`],
        ["@earendil-works/pi-ai/oauth", "// OAuth declarations are type-only in Pi 1.0.0."],
        ["@mariozechner/pi-ai/oauth", "// OAuth declarations are type-only in Pi 1.0.0."],
        ["@earendil-works/pi-ai/providers/all", providersAll],
        ["@mariozechner/pi-ai/providers/all", `export * from "@earendil-works/pi-ai/providers/all";`],
        ["@earendil-works/pi-ai/api/openai-codex-responses", codexResponsesApi],
        ["@mariozechner/pi-ai/api/openai-codex-responses", `export * from "@earendil-works/pi-ai/api/openai-codex-responses";`],
    ]);
    // These two names always resolve to the host implementation. The port only
    // ships the native transport, so a project-local copy of `@earendil-works/pi-ai`
    // would report counters for a JavaScript transport this runtime never uses.
    const hostOwned = new Set([
        "@earendil-works/pi-ai/api/openai-codex-responses",
        "@mariozechner/pi-ai/api/openai-codex-responses",
    ]);
    registerHooks({
        resolve(name, context, next) {
            if (modules.has(name)) {
                if (!hostOwned.has(name) && !context.parentURL?.startsWith("pi-extension:")) {
                    try { return next(name, context); }
                    catch (err) { if (!["MODULE_NOT_FOUND","ERR_MODULE_NOT_FOUND"].includes(err.code)) throw err; }
                }
                return {url:"pi-extension:"+name, shortCircuit:true};
            }
            try { return next(name, context); }
            catch (err) {
                if (err.code !== "ERR_MODULE_NOT_FOUND" && err.code !== "ERR_UNSUPPORTED_DIR_IMPORT") throw err;
                return resolveSourceImport(name,context,next,err);
            }
        },
        load(url, context, next) {
            if (url.startsWith("pi-extension:")) return {
                format:"module", source:modules.get(url.slice("pi-extension:".length)), shortCircuit:true
            };
            const pathname = url.startsWith("file:") ? new URL(url).pathname : "";
            const typescript = /\.[cm]?ts$/.test(pathname);
            if (typescript && (pathname.includes("/node_modules/") || context.format?.endsWith("-typescript")))
                return loadTypeScriptSource(url, context);
            try { return next(url, context); }
            catch (err) {
                if (!typescript || err.code !== "ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX") throw err;
                return loadTypeScriptSource(url, context);
            }
        }
    });
}

// Programs that `pi.exec` started and that are still running: they end with the host.
const execChildren = new Set();

function execCommand(workspace, command, args, {cwd = workspace, signal, timeout} = {}) {
    return new Promise(resolve => {
        const child = require("node:child_process").spawn(command, args, {
            cwd, shell:false, stdio:["ignore", "pipe", "pipe"]
        });
        execChildren.add(child);
        child.once("error", () => execChildren.delete(child)).once("exit", () => execChildren.delete(child));
        let stdout = "", stderr = "", killed = false, settled = false, exited = false;
        let deadline, forceKill, idle;
        const finish = code => {
            if (settled) return;
            settled = true;
            clearTimeout(deadline);
            clearTimeout(forceKill);
            clearTimeout(idle);
            signal?.removeEventListener("abort", cancel);
            child.stdout.destroy();
            child.stderr.destroy();
            resolve({stdout, stderr, code:code ?? 0, killed});
        };
        const cancel = () => {
            if (killed || exited) return;
            killed = true;
            child.kill("SIGTERM");
            forceKill = setTimeout(() => { if (!exited) child.kill("SIGKILL"); }, 5000);
        };
        // Descendants can inherit a pipe after the requested command exits.
        // Drain active writers, then release a pipe that has gone quiet.
        const drain = () => {
            if (!exited || settled) return;
            clearTimeout(idle);
            idle = setTimeout(() => finish(child.exitCode), 100);
        };
        child.stdout.setEncoding("utf8").on("data", chunk => { stdout += chunk; drain(); });
        child.stderr.setEncoding("utf8").on("data", chunk => { stderr += chunk; drain(); });
        child.once("error", () => finish(1));
        child.once("exit", () => { exited = true; drain(); });
        child.once("close", finish);
        if (timeout > 0) deadline = setTimeout(cancel, timeout);
        if (signal?.aborted) cancel();
        else signal?.addEventListener("abort", cancel, {once:true});
    });
}

function createExtensionEvents() {
    const emitter = new EventEmitter();
    return {
        emit(channel, data) { emitter.emit(channel, data); },
        on(channel, handler) {
            const listener = async data => {
                try { await handler(data); }
                catch (error) { console.error("Event handler error (" + channel + "):", error); }
            };
            emitter.on(channel, listener);
            return () => emitter.off(channel, listener);
        }
    };
}
const events = createExtensionEvents();
class InvalidExtensionFactoryError extends Error {}
const loadedFactories = new Map();
const workspace = process.cwd();
let modulesInstalled = false;

const mcpServers = new Map();
const reportedMcpServers = new Set();
let hasMcpConnector = false;
let boundMcpMode;
function reportUnhandledMcpServers(ctx, update) {
    if (hasMcpConnector) return;
    for (const server of mcpServers.values()) {
        if (reportedMcpServers.has(server.name)) continue;
        reportedMcpServers.add(server.name);
        reportError(server.extensionPath, "register_mcp_server",
            'MCP server "' + server.name + '" is registered, but no loaded extension connects MCP servers; another extension may have replaced the built-in MCP support',
            ctx, update);
    }
}
const providers = new Map();
// Registrations made by extension factories stay queued until the host is
// bound, matching Pi runtime.pendingProviderRegistrations. Invalid queued
// registrations are reported at bind rather than failing extension loading.
const pendingProviderRegistrations = [];
// The native object follows the same registration, rollback and reload as its
// serializable config. Symbols are omitted from provider metadata sent to Rust.
const nativeProviderObject = Symbol("nativeProviderObject");
function registeredNativeProvider(name) {
    return providers.get(name)?.[nativeProviderObject];
}
const providerFacades = new Map();
const registryProviderChanges = new Map();
const registryVirtualChanges = new Map();
const refreshedProviderModels = new Map();
const providerRefreshes = new Map();
const providerPublications = new Map();
const pendingProviderRefreshes = new Set();
const providerResumes = new Map();
let physicalModelIds = new Map();
const virtualModels = new Map();
const virtualKey = (provider, id) => JSON.stringify([provider, id]);
let registryProviders = Object.create(null);
const builtinProviderIds = new Set();
let builtinProviderIdsInitialized = false;
let registryError;
let registryTypes = new Map();
let baseRegistryTypes;
function copyRegistryTypes(source) {
    const copy = new Map();
    for (const [type, groups] of source) {
        const copied = new Map();
        for (const [provider, models] of groups) {
            copied.set(provider, typeof models === "string" ? models : new Map(models));
        }
        copy.set(type, copied);
    }
    return copy;
}
function registryGroup(type,provider,create = false) {
    let groups = registryTypes.get(type);
    if (!groups) {
        if (!create) return undefined;
        groups = new Map();
        registryTypes.set(type, groups);
    }
    let models = groups.get(provider);
    if (typeof models === "string") {
        const indexed = new Map();
        for (const line of models.trimEnd().split("\n")) {
            const model = JSON.parse(line);
            indexed.set(model.id,model);
        }
        groups.set(provider,indexed);
        return indexed;
    }
    if (!models && create) groups.set(provider,models = new Map());
    return models;
}
function updateModelRegistry(snapshot) {
    providerFacades.clear();
    if (!builtinProviderIdsInitialized) {
        for (const name of Object.keys(snapshot.providers)) builtinProviderIds.add(name);
        builtinProviderIdsInitialized = true;
    }
    registryProviders = Object.assign(Object.create(null), snapshot.providers);
    for (const provider of Object.values(registryProviders)) {
        if (provider.availableModelIds) provider.availableModelIds = new Set(provider.availableModelIds);
    }
    registryError = snapshot.error;
    registryTypes = new Map();
    for (const entry of snapshot.models) {
        const type = entry.type ?? "chat";
        if (!registryTypes.has(type)) registryTypes.set(type, new Map());
        if (typeof entry.bundled === "string" && entry.id === undefined) {
            registryTypes.get(type).set(entry.provider,entry.bundled);
        } else registryGroup(type,entry.provider,true).set(entry.id,entry);
    }
    baseRegistryTypes ??= copyRegistryTypes(registryTypes);
}
const modelOperations = new Map();
const fauxOperations = new Map();
let nextFauxOperation = 0;
function fauxRequest(request) {
    const id = ++nextFauxOperation;
    return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
            fauxOperations.delete(id);
            reject(Error(`faux provider operation timed out: ${request.op}`));
        }, 120_000);
        fauxOperations.set(id, {resolve, reject, timer});
        write(JSON.stringify({fauxOperation:{id,...request}})+"\n");
    });
}
const modelHookControllers = new Map();
const modelHookStreams = new Map();
let nextModelOperation = 0;
// `ctx.executeTool()` calls awaiting their outcome from the agent, by call id.
const nestedToolCalls = new Map();
let nextNestedCall = 0;
// The provider SDKs remove lone UTF-16 surrogates from message text. Do so
// before sending it to Rust, whose JSON strings contain Unicode scalar values.
function providerText(text) {
    return typeof text === "string" && !text.isWellFormed()
        ? text.replace(/[\uD800-\uDFFF]/gu, "")
        : text;
}
function mapChanged(items, project) {
    let result = items;
    for (let i = 0; i < items.length; i++) {
        const value = project(items[i]);
        if (value === items[i]) continue;
        if (result === items) result = items.slice();
        result[i] = value;
    }
    return result;
}
function providerTranscript(context) {
    const messages = mapChanged(context.messages, message => {
        const content = Array.isArray(message.content) ? mapChanged(message.content, block => {
            const key = block?.type === "text" ? "text" : block?.type === "thinking" ? "thinking" : undefined;
            if (!key) return block;
            const text = providerText(block[key]);
            return text === block[key] ? block : {...block, [key]:text};
        }) : providerText(message.content);
        return content === message.content ? message : {...message, content};
    });
    return messages === context.messages ? context : {...context, messages};
}
function registryOperation(name, model, context, options = {}, onEvent, sdkProvider = false) {
    const {requestId} = extensionContext.getStore() ?? {};
    try { assertActive(requestId); }
    catch (error) { return Promise.reject(error); }
    const {signal,...settings} = options;
    const supportsHooks = sdkProvider || typeof onEvent === "function";
    if (signal?.aborted) {
        let message = "Request was aborted";
        if (supportsHooks) {
            if (model?.api === "mistral-conversations") message = "The operation was aborted.";
            else if (model?.api !== "openai-codex-responses") message = "Request aborted";
        }
        return Promise.reject(Error(message));
    }
    const callbacks = supportsHooks ? {
        fetch:typeof options.fetch === "function" ? options.fetch : undefined,
        onPayload:typeof options.onPayload === "function" ? options.onPayload : undefined,
        onResponse:typeof options.onResponse === "function" ? options.onResponse : undefined,
        onProviderStreamEvent:typeof options.onProviderStreamEvent === "function" ? options.onProviderStreamEvent : undefined,
    } : {};
    const hooks = supportsHooks ? {
        fetch:callbacks.fetch !== undefined,
        fetchIsGlobal:callbacks.fetch !== undefined && callbacks.fetch === globalThis.fetch,
        onPayload:callbacks.onPayload !== undefined,
        onResponse:callbacks.onResponse !== undefined,
        onProviderStreamEvent:callbacks.onProviderStreamEvent !== undefined,
        signal:signal !== undefined,
    } : undefined;
    const id = ++nextModelOperation;
    return new Promise((resolve, reject) => {
        const abort = () => write(JSON.stringify({requestId,cancelModelOperation:id})+"\n");
        const cleanup = () => signal?.removeEventListener("abort",abort);
        const operation = {id,name,sdkProvider,args:[model,context,settings]};
        if (hooks) operation.hooks = hooks;
        const message = JSON.stringify({requestId,modelOperation:operation});
        modelOperations.set(id,{name,model,resolve,reject,cleanup,onEvent,requestId,callbacks,api:model?.api});
        signal?.addEventListener("abort",abort,{once:true});
        write(message+"\n");
    });
}

async function runModelHook(request) {
    const operation = modelOperations.get(request.operationId);
    const reply = {op:"model_operation_hook_result",hookId:request.hookId};
    if (!operation) {
        reply.error = {name:"Error",message:"Extension context is no longer active"};
        write(JSON.stringify(reply)+"\n");
        return;
    }
    const controller = new AbortController();
    modelHookControllers.set(request.hookId,{controller,operationId:request.operationId});
    let timeoutController;
    let timeoutTimer;
    let timedOut = false;
    try {
        const result = await extensionContext.run({requestId:operation.requestId}, async () => {
            if (request.hook === "fetch") {
                const fetchImpl = operation.callbacks.fetch ?? globalThis.fetch;
                const timeoutIncludesBody = request.stream && operation.api === "mistral-conversations";
                if (request.timeoutMs !== undefined) {
                    timeoutController = new AbortController();
                    timeoutTimer = setTimeout(() => {
                        timedOut = true;
                        timeoutController.abort(new DOMException("The operation was aborted due to timeout",
                            timeoutIncludesBody ? "TimeoutError" : "AbortError"));
                    }, request.timeoutMs);
                }
                const signal = timeoutController ? AbortSignal.any([controller.signal, timeoutController.signal])
                    : request.signal === true ? controller.signal : undefined;
                const response = await fetchImpl(request.url,{...request.init,signal});
                if (!timeoutIncludesBody) clearTimeout(timeoutTimer);
                const headers = {};
                response.headers.forEach((value,name) => {headers[name] = value;});
                if (request.stream === true) {
                    let reader;
                    const bodyTimer = timeoutIncludesBody ? timeoutTimer : undefined;
                    const timeoutSignal = timeoutIncludesBody ? timeoutController?.signal : undefined;
                    const header = {operationId:request.operationId, hookId:request.hookId};
                    const onBodyTimeout = () => {
                        write(JSON.stringify({...header, op:"model_operation_hook_stream_error",
                            error:{name:"TimeoutError",message:timeoutSignal.reason.message}})+"\n");
                        controller.abort(timeoutSignal.reason);
                    };
                    const close = () => {
                        clearTimeout(bodyTimer);
                        timeoutSignal?.removeEventListener("abort", onBodyTimeout);
                        modelHookStreams.delete(request.hookId);
                        controller.signal.removeEventListener("abort", abort);
                        reader?.releaseLock();
                    };
                    const abort = () => {
                        const pending = reader ? reader.cancel(controller.signal.reason)
                            : response.body?.cancel(controller.signal.reason);
                        Promise.resolve(pending).catch(() => {}).finally(close);
                    };
                    controller.signal.addEventListener("abort", abort, {once:true});
                    modelHookStreams.set(request.hookId, {
                        controller, operationId:request.operationId,
                        read:() => extensionContext.run({requestId:operation.requestId}, async () => {
                            try {
                                reader ??= response.body?.getReader();
                                if (reader) {
                                    for (;;) {
                                        const {done,value} = await reader.read();
                                        if (timeoutSignal?.aborted) return;
                                        if (done) break;
                                        if (!value.byteLength) continue;
                                        write(JSON.stringify({...header, op:"model_operation_hook_chunk",
                                            data:Buffer.from(value).toString("base64")})+"\n");
                                        return;
                                    }
                                }
                                write(JSON.stringify({...header, op:"model_operation_hook_stream_end"})+"\n");
                            } catch (error) {
                                if (timeoutSignal?.aborted) return;
                                write(JSON.stringify({...header, op:"model_operation_hook_stream_error",
                                    error:{name:error?.name ?? "Error",message:error?.message ?? String(error),code:error?.code}
                                })+"\n");
                            }
                            close();
                        }),
                    });
                    if (timeoutIncludesBody) {
                        timeoutTimer = undefined; // The body now owns the request timer.
                        if (timeoutSignal?.aborted) onBodyTimeout();
                        else timeoutSignal?.addEventListener("abort", onBodyTimeout, {once:true});
                    }
                    return {status:response.status,statusText:response.statusText,headers,stream:true};
                }
                return {status:response.status,statusText:response.statusText,headers,body:await response.text()};
            }
            if (request.hook === "onPayload") {
                const value = await operation.callbacks.onPayload?.(request.payload,request.model);
                return value === undefined ? request.payload : value;
            }
            if (request.hook === "onResponse") {
                await operation.callbacks.onResponse?.({status:request.status,headers:request.headers},request.model);
                return {defined:true,value:null};
            }
            if (request.hook === "onProviderStreamEvent") {
                await operation.callbacks.onProviderStreamEvent?.(request.data,operation.model);
                return request.data;
            }
            throw Error(`Unknown model operation hook ${request.hook}`);
        });
        reply.result = result;
    } catch (error) {
        reply.timedOut = timedOut && !controller.signal.aborted;
        reply.error = {name:error?.name ?? "Error",message:error?.message ?? String(error),code:error?.code};
    } finally {
        if (timeoutTimer !== undefined) clearTimeout(timeoutTimer);
        modelHookControllers.delete(request.hookId);
    }
    write(JSON.stringify(reply)+"\n");
}
let modelStreamApi;
function registryChat(name, model, context, options, sdkProvider = false) {
    const stream = builtinCatalogApi.createAssistantMessageEventStream();
    const state = {};
    const dispatch = async () => {
        const transcript = transcriptApi.normalizeContext(context);
        let target = model;
        let settings = options;
        if (model?.api === "pi-virtual") {
            const label = `${model.provider}/${model.id}`;
            if (name !== "models.streamSimple") {
                throw Error(`Virtual model ${label} must be routed before streaming`);
            }
            const definition = virtualModels.get(virtualKey(model.provider,model.id))?.definition;
            if (!definition) throw Error(`Virtual model ${label} is not registered.`);
            const {ctx} = extensionContext.getStore() ?? {};
            const {messages} = transcript;
            const last = messages.findLast(message => message.role === "assistant" &&
                !["error","aborted"].includes(message.stopReason));
            const previous = last && ctx.modelRegistry.find(last.provider,last.model);
            const route = await definition.route({
                model,reason:"direct",thinkingLevel:options?.reasoning ?? "off",messages,
                ...(previous && {previous:{model:previous,thinkingLevel:last.thinkingLevel}}),
                signal:options?.signal,
            },ctx);
            const routed = route.model;
            const description = `Virtual model ${label} routed to ${routed?.provider}/${routed?.id}`;
            target = ctx.modelRegistry.find(routed?.provider,routed?.id);
            if (!target || target.api === "pi-virtual") {
                throw Error(`${description}, which is not a physical model.`);
            }
            if (!ctx.modelRegistry.hasConfiguredAuth(target)) {
                throw Error(`${description}, which has no credentials.`);
            }
            settings = {...options,reasoning:route.thinkingLevel};
            if (model.provider !== target?.provider) {
                delete settings.apiKey;
                delete settings.headers;
                delete settings.env;
            }
        }
        const signatureInPartial = [
            "openai-responses", "azure-openai-responses", "openai-codex-responses",
            "google-generative-ai", "google-vertex",
        ].includes(target.api);
        return registryOperation(name, target, providerTranscript(transcript), settings, (event, args, toolCall) => {
            modelStreamApi.publishModelDelta(stream, state, event, args, signatureInPartial, toolCall);
        }, sdkProvider);
    };
    dispatch().then(message => {
        const reason = message.stopReason;
        stream.push(reason === "error" || reason === "aborted"
            ? {type:"error",reason,error:message}
            : {type:"done",reason,message});
    }, error => {
        const reason = options?.signal?.aborted ? "aborted" : "error";
        const message = {
            role:"assistant",content:[],api:model?.api,provider:model?.provider,model:model?.id,
            timestamp:Date.now(),stopReason:reason,errorMessage:error.message,
            usage:{input:0,output:0,cacheRead:0,cacheWrite:0,totalTokens:0,cost:{input:0,output:0,cacheRead:0,cacheWrite:0,total:0}}
        };
        stream.push({type:"error",reason,error:message});
    }).finally(() => stream.end());
    return stream;
}
function agentProviderModels(name) {
    const configured = refreshedProviderModels.get(name) ?? providers.get(name)?.models;
    if (Array.isArray(configured)) return configured;
    const result = [];
    for (const type of registryTypes.keys()) {
        const group = registryGroup(type,name);
        if (group) result.push(...group.values());
    }
    return result;
}
const configValueCommandCache = new Map();
const CONFIG_ENV_NAME_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;
const CONFIG_ENV_PREFIX_RE = /^[A-Za-z_][A-Za-z0-9_]*/;
function parseConfigValueTemplate(config) {
    const parts = [];
    let index = 0;
    while (index < config.length) {
        const dollar = config.indexOf("$", index);
        if (dollar < 0) {
            if (index < config.length) parts.push({type:"literal", value:config.slice(index)});
            break;
        }
        if (dollar > index) parts.push({type:"literal", value:config.slice(index, dollar)});
        const next = config[dollar + 1];
        if (next === "$" || next === "!") {
            parts.push({type:"literal", value:next});
            index = dollar + 2;
            continue;
        }
        if (next === "{") {
            const end = config.indexOf("}", dollar + 2);
            if (end < 0) {
                parts.push({type:"literal", value:"$"});
                index = dollar + 1;
                continue;
            }
            const name = config.slice(dollar + 2, end);
            if (CONFIG_ENV_NAME_RE.test(name)) parts.push({type:"env", name});
            else parts.push({type:"literal", value:config.slice(dollar, end + 1)});
            index = end + 1;
            continue;
        }
        const match = config.slice(dollar + 1).match(CONFIG_ENV_PREFIX_RE);
        if (match) {
            parts.push({type:"env", name:match[0]});
            index = dollar + 1 + match[0].length;
        } else {
            parts.push({type:"literal", value:"$"});
            index = dollar + 1;
        }
    }
    return parts;
}
function isCommandConfigValue(config) {
    return config.startsWith("!");
}
function configValueEnvVarNames(config) {
    if (isCommandConfigValue(config)) return [];
    const names = [];
    for (const part of parseConfigValueTemplate(config)) {
        if (part.type === "env" && !names.includes(part.name)) names.push(part.name);
    }
    return names;
}
function resolveEnvConfigValue(name, env) {
    return env?.[name] || process.env[name] || undefined;
}
function executeConfigCommand(command) {
    if (configValueCommandCache.has(command)) return configValueCommandCache.get(command);
    let value;
    try {
        value = require("node:child_process").execSync(command, {
            encoding:"utf-8", timeout:10000, stdio:["ignore","pipe","ignore"],
        }).trim() || undefined;
    } catch {
        value = undefined;
    }
    configValueCommandCache.set(command, value);
    return value;
}
function resolveConfigValue(config, env) {
    if (isCommandConfigValue(config)) return executeConfigCommand(config.slice(1));
    let value = "";
    for (const part of parseConfigValueTemplate(config)) {
        if (part.type === "literal") value += part.value;
        else {
            const resolved = resolveEnvConfigValue(part.name, env);
            if (resolved === undefined) return undefined;
            value += resolved;
        }
    }
    return value;
}
function resolveConfigValueOrThrow(config, description, env) {
    const value = resolveConfigValue(config, env);
    if (value !== undefined) return value;
    if (isCommandConfigValue(config)) {
        throw Error(`Failed to resolve ${description} from shell command: ${config.slice(1)}`);
    }
    const missing = configValueEnvVarNames(config).filter(name => resolveEnvConfigValue(name, env) === undefined);
    if (missing.length === 1) {
        throw Error(`Failed to resolve ${description} from environment variable: ${missing[0]}`);
    }
    if (missing.length > 1) {
        throw Error(`Failed to resolve ${description} from environment variables: ${missing.join(", ")}`);
    }
    throw Error(`Failed to resolve ${description}`);
}
function resolveHeadersOrThrow(headers, description, env) {
    if (!headers) return undefined;
    const resolved = {};
    for (const [key, value] of Object.entries(headers)) {
        resolved[key] = resolveConfigValueOrThrow(value, `${description} header "${key}"`, env);
    }
    return Object.keys(resolved).length > 0 ? resolved : undefined;
}
async function configContextEnv(values, ctx, explicit) {
    const env = {...explicit};
    for (const name of new Set(values.flatMap(configValueEnvVarNames))) {
        if (env[name] !== undefined) continue;
        const value = await ctx.env(name);
        if (value !== undefined) env[name] = value;
    }
    return Object.keys(env).length > 0 ? env : undefined;
}
function withConfiguredAuth(auth, headers, authHeader) {
    let merged = auth.headers || headers ? {...auth.headers, ...headers} : undefined;
    if (authHeader) {
        if (!auth.apiKey) throw Error("authHeader requires a resolved API key");
        merged = {...merged, Authorization:`Bearer ${auth.apiKey}`};
    }
    return {...auth, headers:merged};
}
function namedApiKeyAuth(providerId, config) {
    const rawKey = config.apiKey;
    const rawHeaders = config.headers;
    const authHeader = config.authHeader ?? false;
    return {
        name:"API key",
        login:async interaction => ({type:"api_key", key:await interaction.prompt({type:"secret", message:"Enter API key"})}),
        check:async input => {
            if (input.credential) {
                if (input.credential.key) return {type:"api_key", source:"stored credential"};
                return undefined;
            }
            if (rawKey !== undefined) {
                if (isCommandConfigValue(rawKey)) return {type:"api_key", source:"configured API key"};
                for (const name of configValueEnvVarNames(rawKey)) {
                    if (await input.ctx.env(name) === undefined) return undefined;
                }
                return {type:"api_key", source:"configured API key"};
            }
            return undefined;
        },
        resolve:async input => {
            let result;
            if (input.credential) {
                result = input.credential.key
                    ? {auth:{apiKey:input.credential.key}, env:input.credential.env, source:"stored credential"}
                    : undefined;
            } else if (rawKey !== undefined) {
                const env = await configContextEnv([rawKey], input.ctx);
                result = {auth:{apiKey:resolveConfigValueOrThrow(rawKey, `API key for provider "${providerId}"`, env)}, source:"configured API key"};
            }
            if (!result) return undefined;
            const explicitEnv = {...(input.credential?.env ?? {}), ...(result.env ?? {})};
            const headerEnv = await configContextEnv(Object.values(rawHeaders ?? {}), input.ctx, explicitEnv);
            const headers = resolveHeadersOrThrow(rawHeaders, `provider "${providerId}"`, headerEnv);
            return {...result, auth:withConfiguredAuth(result.auth, headers, authHeader)};
        },
    };
}
function adaptNamedOAuth(providerId, config) {
    const oauth = config.oauth;
    const rawHeaders = config.headers;
    const authHeader = config.authHeader ?? false;
    return {
        name:oauth.name,
        isSubscription:oauth.isSubscription,
        login:async callbacks => {
            const credential = await oauth.login({
                onAuth:info => callbacks.notify({type:"auth_url", ...info}),
                onDeviceCode:info => callbacks.notify({type:"device_code", ...info}),
                onPrompt:prompt => callbacks.prompt({type:"text", ...prompt}),
                onProgress:message => callbacks.notify({type:"progress", message}),
                onManualCodeInput:() => callbacks.prompt({type:"manual_code", message:"Paste the authorization code"}),
                onSelect:prompt => callbacks.prompt({type:"select", ...prompt}),
                signal:callbacks.signal,
            });
            return {...credential, type:"oauth"};
        },
        refresh:async (credential, signal) => ({...await oauth.refreshToken(credential, signal), type:"oauth"}),
        toAuth:async credential => {
            const auth = {apiKey:oauth.getApiKey(credential)};
            const env = credential.env;
            const headers = resolveHeadersOrThrow(rawHeaders, `provider "${providerId}"`,
                typeof env === "object" && env !== null ? env : undefined);
            return withConfiguredAuth(auth, headers, authHeader);
        },
    };
}
function namedProviderAuth(providerId, config) {
    const oauth = config.oauth ? adaptNamedOAuth(providerId, config) : undefined;
    const apiKey = config.apiKey !== undefined || !oauth ? namedApiKeyAuth(providerId, config) : undefined;
    return {...(apiKey && {apiKey}), ...(oauth && {oauth})};
}
function providerFacade(name) {
    const native = registeredNativeProvider(name);
    if (native) return native;
    if (providerFacades.has(name)) return providerFacades.get(name);
    const config = providers.get(name);
    const status = registryProviders[name];
    const virtual = [...virtualModels.values()].some(({model}) => model.provider === name);
    if (!config && !status && !virtual) return undefined;
    const allModels = () => agentProviderModels(name);
    const chatModels = () => allModels().filter(model => (model.type ?? "chat") === "chat");
    const stream = config?.streamSimple && ((model,context,options) =>
        config.streamSimple(model,context,options));
    const facade = virtual
        ? {
            id:name,
            name:config?.name ?? status?.name ?? name,
            auth:{},
            getModels:chatModels,
            stream:stream ?? ((model,context,options) => registryChat("models.stream",model,context,options)),
            streamSimple:stream ?? ((model,context,options) => registryChat("models.streamSimple",model,context,options)),
        }
        : {
            id:name,
            name:config?.name ?? status?.name ?? name,
            ...(config?.baseUrl !== undefined && {baseUrl:config.baseUrl}),
            ...(config && {headers:undefined, refreshModels:config.refreshModels}),
            auth:config ? namedProviderAuth(name, config) : {},
            getModels:chatModels,
            getAllModels:allModels,
            filterModels:undefined,
            filterAllModels:undefined,
            stream:stream ?? ((model,context,options) => registryChat("models.stream",model,context,options)),
            streamSimple:stream ?? ((model,context,options) => registryChat("models.streamSimple",model,context,options)),
        };
    providerFacades.set(name,facade);
    return facade;
}
async function resolveNativeAuth(name) {
    const native = registeredNativeProvider(name);
    if (!native?.auth) return undefined;
    try {
        if (typeof native.auth.apiKey?.resolve === "function") {
            return await native.auth.apiKey.resolve({});
        }
    } catch {}
    return undefined;
}
function providerAuthOperation(provider) {
    const names = registryProviders[provider]?.configEnvNames;
    const values = names?.length ? Object.fromEntries(names.map(name => [name, process.env[name] ?? null])) : undefined;
    return registryOperation("models.getProviderAuth",provider,values);
}

function modelRegistry() {
    const ofType = (type,provider,available = false) => {
        const result = [];
        for (const name of provider === undefined ? registryTypes.get(type)?.keys() ?? [] : [provider]) {
            const status = registryProviders[name];
            if (available && !status?.configured) continue;
            for (const model of registryGroup(type,name)?.values() ?? []) {
                if (!available || model.api === "pi-virtual" || !status.availableModelIds || status.availableModelIds.has(model.id)) {
                    result.push(model);
                }
            }
        }
        return result;
    };
    const find = (type,provider,id) => {
        const model = registryGroup(type,provider)?.get(id);
        const config = providers.get(provider);
        if (!model || !config || registeredNativeProvider(provider) || "headers" in model) return model;
        return {...model, headers:config.headers};
    };
    return {
        getAll:() => ofType("chat"),
        find:(provider,id) => find("chat",provider,id),
        findOfType:find, getModelOfType:find, getModelsOfType:ofType,
        async getAvailableOfType(type,provider,options) {
            await refreshPendingProviders(provider, options?.signal);
            const available = await registryOperation("models.getAvailableOfType",type,provider,options);
            return available.map(model => find(type,model.provider,model.id) ?? model);
        },
        getAvailable:() => ofType("chat",undefined,true),
        hasConfiguredAuth:model => registryProviders[model.provider]?.configured === true,
        getProviderAuthStatus:provider => ({...registryProviders[provider]?.status ?? {configured:false}}),
        getProviderDisplayName:provider => registryProviders[provider]?.name ?? provider,
        isUsingOAuth:model => registryProviders[model.provider]?.oauth === true,
        getError:() => registryError,
        async refresh(options) {
            if (options?.signal?.aborted) return {aborted:true,errors:new Map()};
            const callbackErrors = await refreshRegisteredProviders(options);
            if (options?.signal?.aborted) return {aborted:true,errors:callbackErrors};
            const {aborted,errors} = await registryOperation("models.refresh",undefined,undefined,options);
            return {
                aborted:aborted || options?.signal?.aborted === true,
                errors:new Map([...errors.map(([provider,message]) => [provider,Error(message)]), ...callbackErrors]),
            };
        },
        getProvider:provider => providerFacade(provider),
        getRegisteredNativeProvider:provider => registeredNativeProvider(provider),
        getRegisteredProviderConfig(provider) {
            if (registeredNativeProvider(provider)) return undefined;
            const config = providers.get(provider);
            if (!config) return undefined;
            const {streamSimple,oauth,refreshModels,...rest} = config;
            return {
                ...rest,
                ...(streamSimple !== undefined && {streamSimple}),
                ...(oauth !== undefined && {oauth}),
                ...(refreshModels !== undefined && {refreshModels}),
            };
        },
        getRegisteredProviderIds:() => [...providers.keys()],
        registerProvider(providerOrName,config) {
            registryProviderApi().registerProvider(providerOrName,config);
        },
        unregisterProvider(name) {
            registryProviderApi().unregisterProvider(name);
        },
        registerVirtualModel(definition) {
            registryVirtualModelApi().registerVirtualModel(definition);
        },
        unregisterVirtualModel(provider,id) {
            registryVirtualModelApi().unregisterVirtualModel(provider,id);
        },
        async getProviderAuth(provider) {
            const native = await resolveNativeAuth(provider);
            if (native !== undefined) return native;
            if (registeredNativeProvider(provider)) return undefined;
            return (await providerAuthOperation(provider)) ?? undefined;
        },
        async getApiKeyForProvider(provider) {
            const native = await resolveNativeAuth(provider);
            if (native !== undefined) return native.auth?.apiKey;
            if (registeredNativeProvider(provider)) return undefined;
            try {
                return (await providerAuthOperation(provider))?.auth.apiKey;
            } catch {
                return undefined;
            }
        },
        async getApiKeyAndHeaders(model) {
            try {
                return await registryOperation("models.getApiKeyAndHeaders",model);
            } catch (error) {
                return {ok:false,error:error.message};
            }
        },
        stream:(model,context,options) => registryChat("models.stream",model,context,options),
        streamSimple:(model,context,options) => registryChat("models.streamSimple",model,context,options),
        complete:(model,context,options) => registryChat("models.stream",model,context,options).result(),
        classify:(model,context,options) => registryOperation("models.classify",model,context,options),
        generateImages:(model,context,options) => registryOperation("models.generateImages",model,context,options),
    };
}
const contextModelRegistry = modelRegistry();
async function refreshPendingProviders(provider, signal) {
    const selected = provider === undefined
        ? [...pendingProviderRefreshes]
        : pendingProviderRefreshes.has(provider) ? [provider] : [];
    if (selected.length === 0 || signal?.aborted) return;
    try {
        const result = await contextModelRegistry.refresh({providers:selected,allowNetwork:false,signal});
        for (const [id,error] of result.errors) console.error(`Model refresh for ${id}: ${error.message}`);
    } catch (error) {
        if (!signal?.aborted) console.error(`Model refresh: ${error.message}`);
    }
}
function publishVirtualModels() {
    const groups = Object.create(null);
    for (const {model} of virtualModels.values()) {
        (groups[model.provider] ??= Object.create(null))[model.id] = model;
    }
    write(JSON.stringify({virtualModels:groups}) + "\n");
}
function applyVirtualModel({provider, id, definition}, runtime = false) {
    const key = virtualKey(provider, id);
    if (!definition) {
        virtualModels.delete(key);
        return;
    }
    if (!provider.trim() || !id.trim()) throw Error("Virtual model provider and id must not be empty.");
    const listed = runtime ? registryGroup("chat",provider)?.get(id) : undefined;
    const physical = runtime
        ? listed && listed.api !== "pi-virtual"
        : physicalModelIds.get(provider)?.has(id);
    const registeredModels = refreshedProviderModels.get(provider) ?? providers.get(provider)?.models;
    if (!virtualModels.has(key) && (physical || registeredModels?.some(model =>
        (model.type ?? "chat") === "chat" && model.id === id
    ))) {
        throw Error(`Virtual model ${provider}/${id} conflicts with a physical model.`);
    }
    const levels = definition.thinkingLevels ?? ["off"];
    const thinkingLevelMap = Object.fromEntries(["off","minimal","low","medium","high","xhigh","max"].map(level => [level,levels.includes(level) ? level : null]));
    const model = {
        provider,id,name:definition.name,api:"pi-virtual",baseUrl:"",
        reasoning:levels.some(level => level !== "off"),thinkingLevelMap,
        input:definition.input ?? ["text","image"],cost:{input:0,output:0,cacheRead:0,cacheWrite:0},
        contextWindow:definition.contextWindow ?? 0,maxTokens:definition.maxTokens ?? 0,
    };
    virtualModels.set(key,{model,definition});
}
function virtualModelApi(path, changes) {
    function apply(change) {
        if (path !== null && !activeExtensions.has(path)) throw Error("Extension runtime is no longer active");
        if (!loadingExtensions) {
            applyVirtualModel(change,true);
            const {provider,id} = change;
            invalidateProviderFacade(provider);
            const key = virtualKey(provider,id);
            const chat = registryGroup("chat",provider,!!change.definition);
            if (change.definition) {
                chat?.set(id,virtualModels.get(key).model);
                registryProviders[provider] ??= {name:provider,configured:true,oauth:false,status:{configured:true,source:"environment",label:"virtual"}};
            } else if (chat?.get(id)?.api === "pi-virtual") {
                chat.delete(id);
                if (registryProviders[provider]?.status.label === "virtual" && ![...virtualModels.values()].some(({model}) => model.provider === provider)) {
                    delete registryProviders[provider];
                }
            }
            publishVirtualModels();
        }
        changes.set(virtualKey(change.provider,change.id),change);
    }
    return {
        registerVirtualModel(definition) { apply({provider:definition.provider,id:definition.id,definition}); },
        unregisterVirtualModel(provider,id) { apply({provider,id}); },
    };
}
function publishProviders() {
    const metadata = Array.from(providers, ([name,config]) => {
        const {streamSimple,oauth,refreshModels,...rest} = config;
        const models = refreshedProviderModels.get(name);
        return [name, {...rest,...(models && {models}),...(streamSimple && {streamSimple:true}),...(oauth && {oauth:{
            name:oauth.name, isSubscription:oauth.isSubscription, modifyModels:typeof oauth.modifyModels==="function"
        }})}];
    });
    write(JSON.stringify({providers:Object.fromEntries(metadata)}) + "\n");
}
function bindPendingProviders() {
    const errors = [];
    for (const {name,path,config:queued,replace} of pendingProviderRegistrations) {
        const config = replace ? queued : {...providers.get(name),...queued};
        try {
            validateNamedProvider(name,config);
            providers.set(name,config);
            if (config.refreshModels) pendingProviderRefreshes.add(name);
        } catch (err) {
            // Leave any earlier valid registration for this provider intact:
            // Pi validates each queued entry independently at bind time.
            const message = err instanceof Error ? err.message : String(err);
            rememberExtensionError(path,message);
            errors.push({extensionPath:path,event:"register_provider",error:message});
        }
    }
    pendingProviderRegistrations.length = 0;
    publishProviders();
    return {errors};
}
function providerState() {
    return {pending:pendingProviderRegistrations.map(entry => entry.name),active:[...providers.keys()]};
}
function invalidateProviderRefresh(name) {
    providerRefreshes.get(name)?.abort();
    providerRefreshes.delete(name);
    refreshedProviderModels.delete(name);
    pendingProviderRefreshes.delete(name);
}
function validateProviderModels(models) {
    if (models !== undefined && (!Array.isArray(models) || models.some(model => !model || typeof model.id !== "string"))) {
        throw Error("Provider models must have string IDs");
    }
}
function extensionModelDefaults(providerId, definition) {
    const type = definition?.type ?? "chat";
    let group = (baseRegistryTypes ?? registryTypes).get(type)?.get(providerId);
    if (typeof group === "string") group = new Map(group.trimEnd().split("\n").map(line => {
        const model = JSON.parse(line);
        return [model.id, model];
    }));
    const candidates = group ? [...group.values()] : [];
    return candidates.find(model => model.id === definition?.id) ??
        (definition?.api ? candidates.find(model => model.api === definition.api) : undefined) ??
        (type === "chat" ? candidates.find(model => model.api === "openai-completions") : undefined) ??
        candidates[0];
}
function validateNamedProvider(providerId, config) {
    if (config.streamSimple !== undefined && !config.api) {
        throw Error(`Provider ${providerId}: "api" is required when registering streamSimple.`);
    }
    for (const definition of config.models ?? []) {
        const type = definition?.type ?? "chat";
        const defaults = extensionModelDefaults(providerId, definition);
        const api = definition?.api ?? (type === "chat" ? config.api : undefined) ?? defaults?.api;
        if (!api) {
            throw Error(`Provider ${providerId}, model ${definition?.id}: no "api" specified. Set it at model level${type === "chat" ? " or provider level" : ""}.`);
        }
        const baseUrl = definition?.baseUrl ?? config.baseUrl ?? defaults?.baseUrl;
        if (!baseUrl) throw Error(`Provider ${providerId}: "baseUrl" is required when defining custom models.`);
    }
}
function awaitProviderRefresh(callback, signal) {
    if (signal.aborted) return Promise.resolve();
    let abort;
    const cancelled = new Promise(resolve => {
        abort = () => resolve();
        signal.addEventListener("abort",abort,{once:true});
    });
    const work = Promise.resolve().then(() => signal.aborted ? undefined : callback());
    return Promise.race([work,cancelled]).finally(() => signal.removeEventListener("abort",abort));
}
async function refreshRegisteredProviders(options = {}) {
    const errors = new Map();
    const parent = controllers.get(extensionContext.getStore()?.requestId)?.signal;
    await Promise.all([...providers].filter(([name,config]) =>
        config.refreshModels && (options.providers === undefined || options.providers.includes(name))
    ).map(async ([name,config]) => {
        pendingProviderRefreshes.delete(name);
        providerRefreshes.get(name)?.abort();
        const controller = new AbortController();
        providerRefreshes.set(name,controller);
        const signal = AbortSignal.any([controller.signal,options.signal,parent].filter(Boolean));
        const current = () => !signal.aborted && providerRefreshes.get(name) === controller;
        const publish = ({persist,update} = {}) => {
            const existing = providerPublications.get(name) ?? Promise.resolve();
            const publication = existing.catch(() => {}).then(async () => {
                if (!current()) return false;
                if (persist !== undefined &&
                    !await registryOperation("models.persistRefresh",name,persist,{signal})) return false;
                if (!current()) return false;
                update?.();
                return true;
            });
            providerPublications.set(name,publication);
            const clean = () => {
                if (providerPublications.get(name) === publication) providerPublications.delete(name);
            };
            publication.then(clean,clean);
            return publication;
        };
        try {
            for (const allowNetwork of [false,true]) {
                if (!current() || (allowNetwork && options.allowNetwork === false)) break;
                const phase = await registryOperation("models.refreshPhase",name,allowNetwork,{...options,signal});
                if (!current() || (allowNetwork && !phase.networkEnabled)) break;
                if (allowNetwork && phase.credentialError) throw Error(phase.credentialError);
                if (allowNetwork && !phase.credential) break;
                const refreshed = await awaitProviderRefresh(() => config.refreshModels({
                    stored:phase.stored ?? undefined, credential:phase.credential ?? undefined,
                    allowNetwork, force:allowNetwork ? options.force : undefined, signal, publish,
                }),signal);
                if (!current()) break;
                validateProviderModels(refreshed);
                if (refreshed?.some(model => (model.type ?? "chat") === "chat" && virtualModels.has(virtualKey(name,model.id)))) {
                    throw Error(`Provider ${name} returned a model that conflicts with a virtual model`);
                }
                if (refreshed !== undefined) {
                    const models = await registryOperation("models.resolveRefreshed",name,refreshed,{signal});
                    await publish({update:() => {
                        refreshedProviderModels.set(name,models);
                        publishProviders();
                    }});
                }
                if (phase.credentialError) throw Error(phase.credentialError);
            }
        } catch (error) {
            if (current()) errors.set(name,error instanceof Error ? error : Error(String(error)));
        } finally {
            if (providerRefreshes.get(name) === controller) providerRefreshes.delete(name);
        }
    }));
    return errors;
}
function invalidateProviderFacade(name) {
    providerFacades.delete(name);
}
function nativeProviderConfig(provider) {
    const models = typeof provider.getModels === "function" ? provider.getModels() : [];
    validateProviderModels(models);
    const normalized = models.map(model => ({
        ...model,
        provider: model.provider ?? provider.id,
        ...(model.baseUrl === undefined && provider.baseUrl !== undefined && {baseUrl:provider.baseUrl}),
    }));
    const api = normalized.find(model => typeof model.api === "string" && model.api)?.api;
    const stream = provider.streamSimple ?? provider.stream;
    if (typeof stream !== "function") throw Error(`Native provider ${provider.id} must define stream() or streamSimple().`);
    return {
        name:provider.name ?? provider.id,
        ...(provider.baseUrl !== undefined && {baseUrl:provider.baseUrl}),
        ...(provider.headers !== undefined && {headers:provider.headers}),
        ...(normalized.length > 0 && {models:normalized}),
        ...(api && {api}),
        native:true,
        [nativeProviderObject]:provider,
        streamSimple(model, context, options) {
            return (provider.streamSimple ?? provider.stream)(model, context, options);
        },
    };
}
function localProviderStatus(config, previous) {
    if (config.apiKey !== undefined) {
        if (isCommandConfigValue(config.apiKey)) return {configured:true, source:"models_json_command"};
        const names = configValueEnvVarNames(config.apiKey);
        if (names.length > 0) {
            return names.every(name => resolveEnvConfigValue(name) !== undefined)
                ? {configured:true, source:"environment", label:names.join(", ")}
                : {configured:false};
        }
        return {configured:true, source:"fallback"};
    }
    return previous.status ?? {configured:false};
}
function syncLocalProvider(name, config) {
    const previous = registryProviders[name] ?? {};
    const oauth = config.oauth !== undefined ? true : previous.oauth === true;
    const status = localProviderStatus(config, previous);
    registryProviders[name] = {
        name:config.name ?? config.oauth?.name ?? previous.name ?? name,
        configured:status.configured === true,
        oauth,
        status,
        ...(previous.availableModelIds && {availableModelIds:previous.availableModelIds}),
    };
    if (Array.isArray(config.models)) {
        for (const groups of registryTypes.values()) {
            if (groups.has(name)) groups.set(name,new Map());
        }
        for (const model of config.models) {
            if (!model || typeof model.id !== "string") continue;
            const type = model.type ?? "chat";
            const entry = {...model,provider:model.provider ?? name};
            if (entry.api === undefined && config.api !== undefined) entry.api = config.api;
            if (entry.baseUrl === undefined && config.baseUrl !== undefined) entry.baseUrl = config.baseUrl;
            if (!registryTypes.has(type)) registryTypes.set(type,new Map());
            registryGroup(type,name,true).set(entry.id,entry);
        }
    }
    invalidateProviderFacade(name);
}
function removeLocalProvider(name) {
    if (!builtinProviderIds.has(name)) {
        delete registryProviders[name];
        for (const groups of registryTypes.values()) groups.delete(name);
    }
    invalidateProviderFacade(name);
}
function providerApi(path, changes) {
    function apply(name, config, patch, replace = false) {
        if (path !== null && !activeExtensions.has(path)) throw Error("Extension runtime is no longer active");
        if (typeof name !== "string") throw Error("Expected a provider name");
        invalidateProviderRefresh(name);
        invalidateProviderFacade(name);
        if (!(loadingExtensions && path !== null)) {
            if (config === undefined) providers.delete(name);
            else providers.set(name,config);
        } else if (config === undefined) {
            changes.registrations = (changes.registrations ?? []).filter(entry => entry.name !== name);
            for (let i=pendingProviderRegistrations.length-1;i>=0;i--) {
                if (pendingProviderRegistrations[i].name === name) pendingProviderRegistrations.splice(i,1);
            }
        } else {
            (changes.registrations ??= []).push({name,path,config,replace});
        }
        const previous = changes.get(name);
        changes.set(name, config === undefined ? {replace:true} : {
            replace:replace || previous?.replace === true,
            config:replace ? config : {...previous?.config,...patch},
        });
        if (!loadingExtensions) {
            if (config === undefined) removeLocalProvider(name);
            else syncLocalProvider(name,config);
            if (config?.refreshModels) pendingProviderRefreshes.add(name);
            publishProviders();
        }
    }
    return {
        registerProvider(providerOrName, config) {
            if (typeof providerOrName === "string") {
                if (!config) throw Error("Provider config is required when registering by name");
                if (typeof config !== "object") throw Error("Expected registerProvider(name, config) with a native provider API");
                if (config.refreshModels !== undefined && typeof config.refreshModels !== "function") throw Error("Provider refreshModels must be a function");
                if (!loadingExtensions) validateNamedProvider(providerOrName, config);
                const id = providerOrName;
                const hadNative = Boolean(registeredNativeProvider(id));
                invalidateProviderFacade(id);
                const defined = Object.fromEntries(Object.entries(config).filter(([,value]) => value !== undefined));
                const patch = {...defined};
                const {streamSimple,oauth,refreshModels,...rest} = {...(hadNative ? {} : providers.get(id)), ...patch};
                const {streamSimple:patchStream,oauth:patchOAuth,refreshModels:patchRefresh,...patchData} = patch;
                apply(id,{
                    ...structuredClone(rest),
                    ...(streamSimple !== undefined && {streamSimple}),
                    ...(oauth !== undefined && {oauth}),
                    ...(refreshModels !== undefined && {refreshModels}),
                },{
                    ...structuredClone(patchData),
                    ...(Object.hasOwn(patch,"streamSimple") && {streamSimple:patchStream}),
                    ...(Object.hasOwn(patch,"oauth") && {oauth:patchOAuth}),
                    ...(Object.hasOwn(patch,"refreshModels") && {refreshModels:patchRefresh}),
                },hadNative);
                return;
            }
            if (providerOrName === null || providerOrName === undefined) {
                throw TypeError(`${providerOrName} is not an object (evaluating 'provider.id')`);
            }
            if (typeof providerOrName !== "object" || typeof providerOrName.id !== "string") {
                throw TypeError("undefined is not an object (evaluating 'provider.id.trim')");
            }
            const id = providerOrName.id.trim();
            if (!id) throw Error("Provider id must not be empty.");
            const native = nativeProviderConfig(providerOrName);
            apply(id,native,native,true);
        },
        unregisterProvider(name) {
            invalidateProviderFacade(name);
            apply(name,undefined);
        },
    };
}
function registryProviderApi() {
    return providerApi(null,registryProviderChanges);
}
function registryVirtualModelApi() {
    return virtualModelApi(null,registryVirtualChanges);
}
const extensionContext = new (require("node:async_hooks").AsyncLocalStorage)();
// Extension-created grep/find tools resolve rg/fd through the Rust updater:
// one cache directory, one platform asset choice and one failure message for
// both the native and the extension tool definitions.
const managedToolRequests = new Map();
let nextManagedTool = 0;
function ensureManagedTool(name) {
    const {requestId} = extensionContext.getStore() ?? {};
    // Outside a host request there is no Rust side to ask; the caller falls
    // back to its local resolution.
    if (requestId === undefined) return Promise.resolve(undefined);
    const id = ++nextManagedTool;
    return new Promise(resolve => {
        managedToolRequests.set(id,{requestId,resolve});
        write(JSON.stringify({requestId,ensureTool:{id,name}})+"\n");
    });
}
globalThis[Symbol.for("typo.managed-tools")] = {ensure:ensureManagedTool};
// The public Codex WebSocket debug accessors are synchronous, so the host keeps
// the most recent counters published by the native transport. Reset and close
// have side effects that only Rust can perform and are forwarded.
const codexWebSocketDebugStats = new Map();
globalThis[Symbol.for("typo.codex-websocket-debug")] = {
    get(sessionId) {
        if (typeof sessionId !== "string" || !sessionId) return undefined;
        const stats = codexWebSocketDebugStats.get(sessionId);
        return stats ? {...stats} : undefined;
    },
    reset(sessionId) {
        const session = typeof sessionId === "string" && sessionId ? sessionId : null;
        if (session) codexWebSocketDebugStats.delete(session);
        else codexWebSocketDebugStats.clear();
        write(JSON.stringify({codexWebSocketDebug:{op:"reset",session}})+"\n");
    },
    close(sessionId) {
        const session = typeof sessionId === "string" && sessionId ? sessionId : null;
        write(JSON.stringify({codexWebSocketDebug:{op:"close",session}})+"\n");
    },
};
let loadingExtensions = false;
let activeExtensions = new Set();
function mcpServerApi(path, local) {
    const assertActive = () => {
        if (!activeExtensions.has(path)) throw Error("Extension runtime is no longer active");
    };
    const notify = () => {
        if (loadingExtensions) return;
        const servers = structuredClone([...mcpServers.values()]);
        write(JSON.stringify({mcpServers:servers}) + "\n");
        const active = extensionContext.getStore();
        if (active?.ctx && controllers.has(active.requestId)) {
            reportUnhandledMcpServers(active.ctx, active.update);
        } else if (boundMcpMode) {
            reportUnhandledMcpServers({mode:boundMcpMode}, event => write(JSON.stringify({mcpRegistrationError:event}) + "\n"));
        }
        if (active?.ctx && runtimeState) {
            void (async () => {
                for (const {path,handler} of hooks.get("mcp_servers_change") ?? []) {
                    try { await handler({type:"mcp_servers_change",servers:structuredClone(servers)},active.ctx); }
                    catch (err) { reportError(path,"mcp_servers_change",err,active.ctx,active.update); }
                }
            })();
        }
    };
    return {
        registerMcpServer(name, raw) {
            assertActive();
            const fail = reason => {throw Error('Invalid MCP server registered by extension "' + path + '": ' + reason);};
            if (typeof name !== "string" || !/^[A-Za-z0-9_-]+$/.test(name)) fail('invalid server name "' + name + '" (use letters, digits, "_" and "-")');
            const invalid = reason => fail('server "' + name + '": ' + reason);
            const record = value => value !== null && typeof value === "object" && !Array.isArray(value);
            if (!record(raw)) fail('server "' + name + '" must be an object');
            const config = structuredClone(raw);
            const exposure = value => {
                if (value === "codemode-deferred") return "codemode";
                if (!["codemode","deferred","direct","hidden"].includes(value)) invalid('exposure must be one of "codemode", "deferred", "direct", "hidden"');
                return value;
            };
            if (config.exposure !== undefined) config.exposure = exposure(config.exposure);
            if (config.toolExposure !== undefined) {
                if (!record(config.toolExposure)) invalid("toolExposure must map tool names to exposures");
                for (const key of Object.keys(config.toolExposure)) config.toolExposure[key] = exposure(config.toolExposure[key]);
            }
            if (config.enabled !== undefined && typeof config.enabled !== "boolean") invalid("enabled must be a boolean");
            if (config.description !== undefined && typeof config.description !== "string") invalid("description must be a string");
            if (config.timeout !== undefined && !(typeof config.timeout === "number" && config.timeout > 0 && Number.isFinite(config.timeout))) invalid("timeout must be a positive number of seconds");
            if (config.type === "sse") invalid("legacy SSE transport is not supported; use the streamable HTTP URL");
            const strings = (key) => {
                if (config[key] !== undefined && !(record(config[key]) && Object.values(config[key]).every(s=>typeof s === "string"))) invalid(key + " must map names to strings");
            };
            if (typeof config.url === "string" && [undefined,"streamable-http","http"].includes(config.type)) {
                if (!URL.canParse(config.url) || !["http:","https:"].includes(new URL(config.url).protocol)) invalid("url must be an http or https URL");
                strings("headers");
                if (config.oauth !== undefined) {
                    const o=config.oauth;
                    if (!record(o)) invalid("oauth must be an object");
                    for (const key of ["clientId","clientSecret","scope"]) if (o[key] !== undefined && typeof o[key] !== "string") invalid("oauth."+key+" must be a string");
                    if (o.clientName !== undefined && !(typeof o.clientName === "string" && o.clientName.trim())) invalid("oauth.clientName must be a non-empty string");
                    if (o.callbackPort !== undefined && !(Number.isInteger(o.callbackPort) && o.callbackPort>0 && o.callbackPort<=65535)) invalid("oauth.callbackPort must be a port number");
                    const loopback = u => ["localhost","127.0.0.1","[::1]"].includes(u.hostname);
                    if (o.callbackUrl !== undefined) {
                        const u = typeof o.callbackUrl === "string" && URL.canParse(o.callbackUrl) && new URL(o.callbackUrl);
                        if (!u || u.protocol!=="http:" || !loopback(u) || u.search || u.hash) invalid("oauth.callbackUrl must be an http URI on localhost, 127.0.0.1, or [::1] without query or fragment");
                        if (u.port && o.callbackPort!==undefined && Number(u.port)!==o.callbackPort) invalid("oauth.callbackUrl and oauth.callbackPort name different ports");
                    }
                    if (o.authServerMetadataUrl !== undefined) {
                        const u = typeof o.authServerMetadataUrl === "string" && URL.canParse(o.authServerMetadataUrl) && new URL(o.authServerMetadataUrl);
                        if (!u || !(u.protocol==="https:" || u.protocol==="http:" && loopback(u))) invalid("oauth.authServerMetadataUrl must be an https URL, or http on localhost, 127.0.0.1, or [::1]");
                    }
                }
                if (config.auth !== undefined) {
                    if (!record(config.auth) || typeof config.auth.provider !== "string" || !config.auth.provider) invalid("auth.provider must be a provider name");
                    const url = new URL(config.url);
                    if (url.protocol !== "https:" && !["localhost","127.0.0.1","[::1]"].includes(url.hostname)) invalid("auth requires an https URL, or http on localhost, 127.0.0.1, or [::1]");
                }
            } else if (typeof config.command === "string" && [undefined,"stdio"].includes(config.type)) {
                if (config.args !== undefined && !(Array.isArray(config.args) && config.args.every(s=>typeof s === "string"))) invalid("args must be an array of strings");
                strings("env");
                if (config.cwd !== undefined && typeof config.cwd !== "string") invalid("cwd must be a string");
            } else fail('server "' + name + '" needs either "command" (stdio) or "url" (streamable HTTP)');
            const owner = mcpServers.get(name)?.extensionPath;
            if (owner !== undefined && owner !== path) throw Error('MCP server "' + name + '" is already registered by extension "' + owner + '"');
            for (const other of mcpServers.keys()) if (other !== name && other.replaceAll("-","_") === name.replaceAll("-","_")) {
                throw Error('MCP server "' + name + '" conflicts with registered server "' + other + '"');
            }
            const server = {name,config,extensionPath:path};
            local.set(name,server);
            mcpServers.set(name,server);
            notify();
        },
        unregisterMcpServer(name) {
            assertActive();
            if (mcpServers.get(name)?.extensionPath !== path) return;
            local.delete(name);
            mcpServers.delete(name);
            notify();
        },
        getMcpServers() {assertActive(); return structuredClone([...mcpServers.values()]);}
    };
}

async function initialize(request) {
    if (request.terminalCapabilities) {
        globalThis[Symbol.for("typo.terminal-capabilities")] = request.terminalCapabilities;
    }
    if (request.agentDir) globalThis[Symbol.for("typo.agent-dir")]=request.agentDir;
    if (!modulesInstalled) {
        const sources = require("node:zlib").inflateRawSync(Buffer.from(request.modules, "base64"));
        Object.assign(request, JSON.parse(sources.toString("utf8")));
        themeApi=await import("data:text/javascript;base64,"+Buffer.from(request.themeApi).toString("base64"));
        globalThis[Symbol.for("typo.extension-themes")]=themeApi;
        const coreApi=await import("data:text/javascript;base64,"+Buffer.from(request.coreApi).toString("base64"));
        globalThis[Symbol.for("typo.core-api")]=coreApi;
        const packageManager=await import("data:text/javascript;base64,"+Buffer.from(request.packageManager).toString("base64"));
        globalThis[Symbol.for("typo.package-manager")]=packageManager;
        const resourceLoader=await import("data:text/javascript;base64,"+Buffer.from(request.resourceLoader).toString("base64"));
        globalThis[Symbol.for("typo.resource-loader")]=resourceLoader;
        const transcriptUrl="data:text/javascript;base64,"+Buffer.from(request.transcriptHelpers).toString("base64");
        transcriptApi=await import(transcriptUrl);
        modelStreamApi=await import("data:text/javascript;base64,"+Buffer.from(request.modelStream).toString("base64"));
        validationUrl="data:text/javascript;base64,"+Buffer.from(request.toolValidation).toString("base64");
        builtinCatalogApi=await import("data:text/javascript;base64,"+Buffer.from(request.builtinCatalog).toString("base64"));
        globalThis[Symbol.for("typo.builtin-catalog")]=builtinCatalogApi;
        globalThis[Symbol.for("typo.registry-chat")]=registryChat;
        globalThis[Symbol.for("typo.faux-rpc")]=fauxRequest;
        globalThis[Symbol.for("typo.registry-operation")] = (name, model, context, options) =>
            registryOperation(name, model, context, options, undefined, true);
        const llamaClassifyUrl = "data:text/javascript;base64," + Buffer.from(request.llamaClassify).toString("base64");
        globalThis[Symbol.for("typo.llama-classify")] = await import(llamaClassifyUrl);
        const tuiUrl = "data:text/javascript;base64," + Buffer.from(request.renderComponents).toString("base64");
        installModuleHooks(request, transcriptUrl, tuiUrl);
        customUi=await import("data:text/javascript;base64,"+Buffer.from(request.customUi).toString("base64"));
        componentTools=await import(tuiUrl);
        globalThis[Symbol.for("typo.editor-components")]=componentTools;
        modulesInstalled = true;
    }
    componentTools.setKittyProtocolActive(request.kittyProtocolActive === true);
    componentTools?.setHostTerminalCapabilities?.(request.terminalCapabilities);
    componentBindings=request.componentBindings;
    globalThis[Symbol.for("typo.select-keybindings")] =
        customUi.createKeybindings(componentBindings,componentTools.matchesKey);
    themeApi.configureThemes(request.themes,request.themeSetting,request.themeAssetsDir,(name,persist)=>{
        if (persist && runtimeState?.settings) {
            if (runtimeState.settings.theme===persist) persist=undefined;
            else runtimeState.settings.theme=persist;
        }
        write(JSON.stringify({themeSelection:{name,persist}})+"\n");
        toolRenderState.clear();
        if(workingLevel!==undefined) publishWorkingStyle(workingLevel);
        customHeader?.invalidate?.();
        for (const {component} of terminalWidgets.values()) component.invalidate?.();
        scheduleWidgets();
    });
    loadingExtensions = true;
    pendingProviderRegistrations.length = 0;
    virtualModels.clear();
    if (request.physicalModelIds) {
        physicalModelIds = new Map(Object.entries(request.physicalModelIds).map(([provider,ids]) => [provider,new Set(ids)]));
    }
    const virtualRegistrations = [];
    markdownTransformers.length = 0;
    activeExtensions = new Set(request.paths.map(info=>info.path));
    mcpServers.clear();
    reportedMcpServers.clear();
    boundMcpMode = undefined;
    const previousRefreshableProviders = new Map([...providers].filter(([,config]) => config.refreshModels));
    const previousRefreshedModels = new Map(refreshedProviderModels);
    const previousPendingRefreshes = new Set(pendingProviderRefreshes);
    for (const controller of providerRefreshes.values()) controller.abort();
    providerRefreshes.clear();
    pendingProviderRefreshes.clear();
    refreshedProviderModels.clear();
    providers.clear();
    sessionCommands = undefined;
    for (const registry of [tools, toolSources, toolRenderState, messageRenderers, entryRenderers, hooks, commands, shortcuts, flagValues]) registry.clear();
    const registeredCommands = [];
    const flags = [];
    const errors = [];
    reportExtensions = [];
    reportExtensionErrors = [];
    for (const sourceInfo of request.paths) {
        const {path} = sourceInfo;
        let registration = loadedFactories.get(path);
        if (!registration) {
            // Typo names this file if it never finishes or ends the process.
            write(JSON.stringify({loading:path}) + "\n");
            let markdownTransformer;
            const localCommands = new Map();
            const localMessages = new Map();
            const localEntries = new Map();
            const localShortcuts = new Map();
            const registered = new Map();
            const localFlags = new Map();
            const pendingDefaults = new Map();
            const listeners = [];
            const localServers = new Map();
            const providerChanges = new Map();
            const virtualChanges = new Map();
            const previousProviders = new Map(providers);
            try {
                const { default:factory } = await import(pathToFileURL(path));
                if (typeof factory !== "function")
                    throw new InvalidExtensionFactoryError(`Extension does not export a valid factory function: ${path}`);
                await factory({ ...providerApi(path,providerChanges), ...virtualModelApi(path,virtualChanges), ...mcpServerApi(path,localServers), events, exec:execCommand.bind(null, workspace), registerTool(tool) {
                    if (!tool || typeof tool.parameters !== "object" || tool.parameters === null || Array.isArray(tool.parameters)) {
                        throw Error(`Tool "${tool?.name}" registered by extension "${path}" must define an object parameter schema.`);
                    }
                    if (typeof tool.name !== "string" || tool.name.length === 0)
                        throw Error(`Tool registered by extension "${path}" must have a non-empty string name.`);
                    if (tool.description !== undefined && typeof tool.description !== "string")
                        throw Error(`Tool "${tool.name}" registered by extension "${path}" must have a string description.`);
                    try { JSON.stringify(tool.parameters); }
                    catch (error) {
                        throw Error(`Tool "${tool.name}" registered by extension "${path}" has a parameter schema that cannot be serialized: ${error.message}`);
                    }
                    if (typeof tool.execute !== "function")
                        rememberExtensionError(path,`Tool "${tool.name}" has no execute(toolCallId, params, signal, onUpdate, ctx) function, so every call will fail.`,null);
                    registered.set(tool.name, tool);
                }, registerMessageRenderer(type, renderer) {
                    localMessages.set(type, renderer);
                }, registerEntryRenderer(type, renderer) {
                    localEntries.set(type, renderer);
                }, registerMarkdownTransformer(transformer) {
                    markdownTransformer = transformer;
                }, getActiveTools() {
                    return [...requireRuntime().activeTools];
                }, setActiveTools(names) {
                    const state = requireRuntime();
                    const loadout = extensionContext.getStore()?.promptLoadout;
                    state.activeTools = [...new Set(names)].filter(name => typeof name === "string" &&
                        (loadout ? loadout.has(name) : !catalog.excluded.has(name) && (!catalog.allowed || catalog.allowed.has(name))));
                    if (!loadout) write(JSON.stringify({activeToolsSelection:state.activeTools}) + "\n");
                }, getAllTools() {
                    const entries = [...registeredToolMap(requireRuntime()).values()];
                    return entries.filter(({name}) => !catalog.excluded.has(name) && (!catalog.allowed || catalog.allowed.has(name)))
                        .map(entry => {
                            const {name, description, parameters, promptGuidelines, exposure = "direct", namespace, annotations} = entry;
                            const info = tools.has(name)
                                ? {name, description, parameters, exposure, ...(namespace && {namespace}), sourceInfo:toolSources.get(name)}
                                : entry;
                            return {...info, promptGuidelines, ...(annotations && {annotations:{...annotations}})};
                        });
                }, getSettings() {
                    return structuredClone(requireRuntime().settings);
                }, async setModel(model) {
                    requireRuntime();
                    const selected = await registryOperation("session.setModel", model);
                    if (!selected) return false;
                    Object.assign(extensionContext.getStore(), {selectedModel:selected});
                    return true;
                }, getSessionName() {
                    return requireRuntime().sessionName ?? undefined;
                }, setSessionName(name) {
                    requireRuntime();
                    const normalized = name.replace(/[\r\n]+/g," ").trim();
                    appendExtensionEntry(path, {type:"session_info",name:normalized});
                    extensionContext.getStore().sessionData.sessionName = normalized || undefined;
                    requireRuntime().sessionName = normalized || undefined;
                }, setLabel(targetId, label) {
                    requireRuntime();
                    const session = extensionContext.getStore()?.sessionData;
                    if (!session?.entries.some(entry => entry.id === targetId)) {
                        throw Error(`Entry ${targetId} not found`);
                    }
                    const entry = appendExtensionEntry(path, {type:"label",targetId,label});
                    if (label) Object.defineProperty(session.labels,targetId,{value:entry,writable:true,configurable:true,enumerable:true});
                    else delete session.labels[targetId];
                }, appendEntry(customType, data) {
                    requireRuntime();
                    if (typeof customType !== "string") throw TypeError("Missing custom entry type");
                    appendExtensionEntry(path, {
                        type:"custom",customType,
                        ...(data !== undefined && {data:structuredClone(data)}),
                    });
                }, sendMessage(message, options) {
                    requireRuntime();
                    const context = extensionContext.getStore();
                    if (!context?.sessionActions || !controllers.has(context.requestId)) {
                        throw Error("Custom messages are unavailable in this extension callback");
                    }
                    const streaming = context.sessionData.streaming ?? !context.ctx.isIdle();
                    void registryOperation("session.sendMessage",message,options,{busy:streaming})
                        .catch(() => {});
                }, sendUserMessage(content, options) {
                    requireRuntime();
                    const context = extensionContext.getStore();
                    if (!context?.sessionActions || !controllers.has(context.requestId)) {
                        throw Error("User messages are unavailable in this extension callback");
                    }
                    const blocked = context.sessionData.manualCompactionPromptError;
                    if (blocked) {
                        // Pi propagates the prompt rejection through sendUserMessage before reporting it.
                        const report = Promise.resolve().then(() => blocked).then(error => {
                            if (controllers.get(context.requestId)?.signal.aborted === false) {
                                context.update({type:"extension_error",extensionPath:"<runtime>",
                                    event:"send_user_message",error});
                            }
                        });
                        (context.promptRejections ??= []).push(report);
                        return;
                    }
                    const streaming = context.sessionData.streaming ?? !context.ctx.isIdle();
                    void registryOperation("session.sendUserMessage",content,options,{busy:streaming})
                        .catch(() => {});
                }, getThinkingLevel() {
                    return requireRuntime().thinkingLevel;
                }, setThinkingLevel(level) {
                    const state = requireRuntime();
                    const context = extensionContext.getStore();
                    if (!context?.sessionActions || !controllers.has(context.requestId)) {
                        throw Error("Thinking level selection is unavailable in this extension callback");
                    }
                    state.thinkingLevel = selectThinkingLevel(context.ctx?.model, level);
                    // The host applies this frame before the callback's result.
                    void registryOperation("session.setThinkingLevel", level).catch(() => {});
                }, getCommands() {
                    requireRuntime();
                    return structuredClone(sessionCommands);
                }, registerCommand(name, definition) {
                    if (typeof name !== "string" || name.length === 0) {
                        throw Error(`Command registered by extension "${path}" must have a non-empty string name. Use pi.registerCommand("name", { description, handler }).`);
                    }
                    if (typeof definition?.handler !== "function") {
                        throw Error(`Command "/${name}" registered by extension "${path}" must define handler().`);
                    }
                    if (/^\/|\s/.test(name))
                        rememberExtensionError(path,`Command "${name}" cannot be typed. Write the name without a slash or spaces.`,null);
                    localCommands.set(name, {...definition, name, sourceInfo});
                }, registerShortcut(key, definition) {
                    localShortcuts.set(key.toLowerCase(), {...definition, path});
                }, registerFlag(name, options) {
                    if (options.default !== undefined && typeof options.default !== options.type)
                        throw Error('Invalid default for flag "' + name + '": expected ' + options.type + ', got ' + typeof options.default);
                    localFlags.set(name, {name,type:options.type,description:options.description,extensionPath:path});
                    if (options.default !== undefined && !flagValues.has(name) && !pendingDefaults.has(name))
                        pendingDefaults.set(name,options.default);
                }, getFlag(name) {
                    if (localFlags.has(name)) return flagValues.has(name) ? flagValues.get(name) : pendingDefaults.get(name);
                }, on(name, handler) {
                    const registeredHandler = (...args) => {
                        const publicContext = handlerContexts.get(args[1]);
                        if (publicContext) args[1] = publicContext;
                        return handler(...args);
                    };
                    if (!EVENT_NAMES.has(name))
                        rememberExtensionError(path,`There is no event called "${name}", so its handler never runs. docs/EXTENSIONS.md lists the events.`,null);
                    const registration = [name, registeredHandler];
                    listeners.push(registration);
                    // During load, initialize() copies each extension's listeners
                    // into the shared hooks. Handlers registered later (from a
                    // command or a dispatch) must enter the shared hooks now.
                    if (!loadingExtensions) {
                        if (!hooks.has(name)) hooks.set(name, []);
                        hooks.get(name).push({handler:registeredHandler, path});
                        // The list returned by initialize does not include it.
                        write(JSON.stringify({subscribedEvents:[name]}) + "\n");
                    }
                    return () => {
                        const index = listeners.indexOf(registration);
                        if (index < 0) return;
                        listeners.splice(index, 1);
                        const bucket = hooks.get(name);
                        if (bucket) {
                            const hookIndex = bucket.findIndex(entry => entry.handler === registeredHandler);
                            if (hookIndex >= 0) bucket.splice(hookIndex, 1);
                            if (bucket.length === 0) hooks.delete(name);
                        }
                    };
                }});
                registration = {markdownTransformer, localMessages, localEntries, providerChanges, virtualChanges, localServers, localCommands, localShortcuts, registered, localFlags, pendingDefaults, listeners};
            } catch (err) {
                providers.clear();
                for (const [name,config] of previousProviders) providers.set(name,config);
                for (const name of localServers.keys()) mcpServers.delete(name);
                const message = plain(err instanceof Error ? err.message : String(err));
                const detail = err instanceof InvalidExtensionFactoryError ? message : "Failed to load extension: " + message;
                registration = {error:`Failed to load extension "${path}": ${detail}`,line:errorLine(path,err)};
            }
            loadedFactories.set(path, registration);
            write(JSON.stringify({loading:null}) + "\n");
        }
        if (registration.error) {
            activeExtensions.delete(path);
            errors.push(registration.error);
            rememberExtensionError(path,registration.error,registration.line);
            continue;
        }
        reportExtensions.push(sourceInfo);
        virtualRegistrations.push({path,changes:registration.virtualChanges});
        for (const [type, renderer] of registration.localMessages) if (!messageRenderers.has(type)) messageRenderers.set(type, renderer);
        for (const [type, renderer] of registration.localEntries) if (!entryRenderers.has(type)) entryRenderers.set(type, renderer);
        if (registration.markdownTransformer) markdownTransformers.push(registration.markdownTransformer);
        const {localCommands, localShortcuts, registered, localFlags, pendingDefaults, listeners} = registration;
        for (const [name,server] of registration.localServers) mcpServers.set(name,server);
        if (loadingExtensions) {
            pendingProviderRegistrations.push(...(registration.providerChanges.registrations ?? []));
        } else {
            for (const [name,change] of registration.providerChanges) {
                if (change.config === undefined) providers.delete(name);
                else providers.set(name, change.replace ? change.config : {...providers.get(name),...change.config});
            }
        }
        for (const flag of localFlags.values()) {
            if (!flags.some(existing => existing.name === flag.name)) flags.push(flag);
        }
        for (const [name,value] of pendingDefaults) {
            if (!flagValues.has(name)) flagValues.set(name,value);
        }
        registeredCommands.push(...localCommands.values());
        for (const [key, shortcut] of localShortcuts) shortcuts.set(key, shortcut);
        for (const [name, handler] of listeners) {
            if (!hooks.has(name)) hooks.set(name, []);
            hooks.get(name).push({handler, path});
        }
        for (const [name, tool] of registered) {
            if (tools.has(name)) continue;
            tools.set(name,tool);
            toolSources.set(name,sourceInfo);
        }
    }
    // Pi keeps the first registration for a name and reports later
    // registrations as diagnostics. Extension load order is authoritative.
    const toolOwners = new Map();
    const flagOwners = new Map();
    for (const {path} of request.paths) {
        const loaded = loadedFactories.get(path);
        if (!loaded || loaded.error) continue;
        for (const name of loaded.registered.keys()) {
            const owner = toolOwners.get(name);
            if (owner && owner !== path) rememberExtensionError(path, `Tool "${name}" conflicts with ${owner}`);
            else toolOwners.set(name, path);
        }
        for (const name of loaded.localFlags.keys()) {
            const owner = flagOwners.get(name);
            if (owner && owner !== path) rememberExtensionError(path, `Flag "--${name}" conflicts with ${owner}`);
            else flagOwners.set(name, path);
        }
    }
    const functions = [...tools.values()].map(({name,description,parameters,outputSchema,constrainedSampling,exposure,
        defaultActive,promptSnippet,promptGuidelines,prepareLoadout,executionMode}) => ({
        name,description,parameters,outputSchema,constrainedSampling,exposure,defaultActive,promptSnippet,
        promptGuidelines,executionMode,hasLoadoutHook:typeof prepareLoadout === "function"
    }));
    const counts = new Map();
    for (const {name} of registeredCommands) counts.set(name, (counts.get(name) ?? 0) + 1);
    const llamaCount = request.namespaceBuiltinLlama ? counts.get("llama") : undefined;
    if (llamaCount) counts.set("llama", llamaCount + 1);
    const seen = new Map();
    for (const command of registeredCommands) {
        let index = (seen.get(command.name) ?? 0) + 1;
        seen.set(command.name, index);
        let invocation = counts.get(command.name) > 1 ? command.name + ":" + index : command.name;
        while (commands.has(invocation)) invocation = command.name + ":" + (++index);
        commands.set(invocation, command);
    }
    if([...commands.values()].some(cmd=>typeof cmd.getArgumentCompletions==="function"))publishWidgets();
    const listed = [...commands].map(([name,{description,sourceInfo}]) => ({name,description,source:"extension",sourceInfo}));
    scopedModels = request.scopedModels;
    let llamaCommand;
    if (llamaCount) {
        let index = llamaCount + 1;
        do { llamaCommand = "llama:" + index++; } while (commands.has(llamaCommand));
    }
    sessionCommandList = listed;
    sessionLlamaCommand = llamaCommand;
    sessionCommands = [...listed, ...request.resourceCommands.map(command =>
        llamaCommand && command.sourceInfo?.path === "builtin:llama.cpp"
            ? {...command, name:llamaCommand}
            : command
    )];
    loadingExtensions = false;
    const initialRefresh = [];
    for (const [name,config] of providers) {
        if (!config.refreshModels) continue;
        if (previousPendingRefreshes.has(name) ||
            config.refreshModels !== previousRefreshableProviders.get(name)?.refreshModels) {
            initialRefresh.push(name);
        } else if (previousRefreshedModels.has(name)) {
            refreshedProviderModels.set(name,previousRefreshedModels.get(name));
        }
    }
    publishProviders();
    if (initialRefresh.length) {
        const refreshErrors = await refreshRegisteredProviders({providers:initialRefresh,allowNetwork:false});
        for (const [provider,error] of refreshErrors) console.error(`Model refresh for ${provider}: ${error.message}`);
    }
    for (const {path,changes} of virtualRegistrations) {
        for (const change of changes.values()) {
            try { applyVirtualModel(change); }
            catch (error) {
                console.error(`Extension ${path} (register_virtual_model): ${error.message}`);
                rememberExtensionError(path,error);
            }
        }
    }
    publishVirtualModels();
    const renderers=[...tools.values()].filter(t=>typeof t.renderCall==="function" || typeof t.renderResult==="function").map(t=>t.name);
    const mcpReplacement = registeredCommands.find(command => command.name === "mcp")?.sourceInfo.path;
    hasMcpConnector = (request.builtinMcp && !mcpReplacement) || hooks.has("mcp_servers_change");
    const subscribedEvents = new Set(hooks.keys());
    if (!hasMcpConnector) subscribedEvents.add("session_start");
    return {transformsMarkdown:markdownTransformers.length > 0, messageRenderers:[...messageRenderers.keys()], entryRenderers:[...entryRenderers.keys()], loadedExtensions:reportExtensions,mcpServers:[...mcpServers.values()], mcpReplacement, llamaCommand, renderers, functions, commands:listed, shortcuts:[...shortcuts].map(([key,s]) => ({key, description:s.description ?? s.path, path:s.path})), events:[...subscribedEvents], flags, errors};
}

function promptSkillList(skills, selected) {
    const tool = selected.includes("read") ? "the read tool" : selected.includes("bash") ? "bash" : undefined;
    const visible = skills.filter(skill => !skill.disableModelInvocation);
    if (!tool || !visible.length) return "";
    const entities = {"&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&apos;"};
    const escape = text => text.replace(/[&<>"']/g, c => entities[c]);
    const entries = visible.map(skill => [
        "  <skill>",
        "    <name>" + escape(skill.name) + "</name>",
        "    <description>" + escape(skill.description) + "</description>",
        "    <location>" + escape(skill.filePath) + "</location>",
        "  </skill>",
    ].join("\n"));
    return [
        "The following skills provide specialized instructions for specific tasks.",
        "Use " + tool + " to load a skill's file when the task matches its description.",
        "When a skill file references a relative path, resolve it against the skill directory (parent of SKILL.md / dirname of the path) and use that absolute path in tool commands.",
        "", "<available_skills>", ...entries, "</available_skills>",
    ].join("\n");
}

async function emit(event, ctx, update) {
    // Pi's event objects have these optional fields present with an undefined
    // value even when the runtime has nothing to report. Keep the key shape so
    // Object.keys()/spread diagnostics see the same payload surface.
    if (event.type === "input" && !Object.hasOwn(event, "streamingBehavior")) event.streamingBehavior = undefined;
    if (event.type === "tool_result" && !Object.hasOwn(event, "usage")) event.usage = undefined;
    if (event.type === "before_agent_start" && event.systemPromptOptions) {
        const options = event.systemPromptOptions;
        for (const key of ["customPrompt", "forceSystemPrompt"]) {
            if (!Object.hasOwn(options, key)) options[key] = undefined;
        }
        if (!Object.hasOwn(options, "appendSystemPrompt")) options.appendSystemPrompt = "";
        if (!Object.hasOwn(options, "contextFiles")) options.contextFiles = [];
        if (!Object.hasOwn(options, "skills")) options.skills = [];
    }
    // Pi snapshots the listener list for each dispatch: handlers removed by an
    // earlier listener still run, and handlers registered mid-dispatch wait
    // until the next event. This also makes nested dispatches independent.
    const listeners = [...(hooks.get(event.type) ?? [])];
    if (event.type === "tool_call") {
        for (const {path,handler} of listeners) {
            let decision;
            try { decision = await handler(event, ctx); }
            catch (err) {
                // The model gets Pi's bare message; the user is told which file it came from.
                if (ctx.mode !== "rpc") reportError(path,event.type,err,ctx,update);
                throw err;
            }
            if (decision && decision.block === undefined && !(typeof decision === "object" && Object.keys(decision).length === 0) && !oddDecisions.has(path)) {
                oddDecisions.add(path);
                if (ctx.mode !== "rpc") reportError(path,event.type,Error("a tool_call handler returned something without `block`, so the call was not stopped. Return { block: true, reason } to stop it."),ctx,update);
            }
            if (decision?.block) return {decision, input:event.input};
        }
        return {input:event.input};
    }
    const changes = {};
    for (const {path,handler} of listeners) {
        try {
            const patch = await handler(event, ctx);
            if (!patch) continue;
            // A change that cannot be sent back would turn the real result into an error.
            JSON.stringify(["content","details","structuredContent","isError","usage"].map(key => patch[key]));
            if (patch.content !== undefined && patch.structuredContent === undefined) {
                delete event.structuredContent;
                delete changes.structuredContent;
            }
            for (const key of ["content","details","structuredContent","isError","usage"]) {
                if (patch[key] !== undefined) changes[key] = event[key] = patch[key];
            }
        } catch (err) {
            if (update || ctx.mode !== "rpc") reportError(path,event.type,err,ctx,update);
            else { rememberExtensionError(path,err); console.error("Extension " + path + " (tool_result): " + String(err)); }
        }
    }
    return changes;
}

const oddDecisions = new Set();
function sessionTree(data) {
    const nodes = new Map();
    for (const entry of data.entries) {
        const bookmark = Object.hasOwn(data.labels,entry.id) ? data.labels[entry.id] : undefined;
        nodes.set(entry.id, {entry:structuredClone(entry),children:[],label:bookmark?.label,labelTimestamp:bookmark?.timestamp});
    }
    const roots = [];
    for (const entry of data.entries) {
        const node = nodes.get(entry.id);
        const parent = nodes.get(entry.parentId);
        if (entry.parentId !== null && parent && parent !== node) parent.children.push(node);
        else roots.push(node);
    }
    for (const node of nodes.values()) {
        node.children.sort((a,b) => Date.parse(a.entry.timestamp) - Date.parse(b.entry.timestamp));
    }
    return roots;
}

function projectionEntries(data) {
    const byId = new Map(data.entries.map(entry => [entry.id,entry]));
    return data.projection.ids.map(id => ({
        sourceEntry:byId.get(id),
        messages:Object.hasOwn(data.projection.messages,id) ? data.projection.messages[id] : []
    }));
}
function projectSession(data) {
    const entries=structuredClone(projectionEntries(data));
    return {entries,messages:entries.flatMap(entry=>entry.messages),
        thinkingLevel:data.projection.thinkingLevel,model:structuredClone(data.projection.model)};
}

// Component factories and terminal input callbacks stay unevaluated outside the TUI.
const noninteractiveControls = {
    onTerminalInput(){return () => {};},
    setWorkingMessage(){},
    setWorkingVisible(){},
    setWorkingIndicator(){},
    setHiddenThinkingLabel(){},
    setFooter(){},
    setHeader(){},
    async custom(){},
    addAutocompleteProvider(){},
    setEditorComponent(){},
    getEditorComponent(){return undefined;},
    getAllThemes(){return [];},
    getTheme(){return undefined;},
    getToolsExpanded(){return false;},
    setToolsExpanded(){}
};

function withUIPrompt(kind,title,run) {
    const promptContext = extensionContext.getStore()?.ctx;
    const outerPrompt = uiPromptDepth++ === 0;
    if (outerPrompt) {
        activeUIPrompt = {kind,title};
        emitUIPromptEvent({type:"ui_prompt_start",reason:"ui_prompt",kind,...(title ? {title} : {})},promptContext);
    }
    const finish = () => {
        if (--uiPromptDepth > 0) return;
        uiPromptDepth = 0;
        const prompt = activeUIPrompt ?? {kind,title};
        activeUIPrompt = undefined;
        emitUIPromptEvent({type:"ui_prompt_end",reason:"ui_prompt",kind:prompt.kind,...(prompt.title ? {title:prompt.title} : {})},promptContext);
    };
    try {
        return run().finally(finish);
    } catch (err) {
        finish();
        throw err;
    }
}
function emitUIPromptEvent(event,ctx) {
    queueMicrotask(() => {
        if (ctx) void emit(event,ctx);
    });
}
// How Typo runs, for an error that belongs to no request.
let sessionMode;
function commandContext(data,signal,update,terminalDialog) {
    sessionMode = data.mode ?? sessionMode;
    const ctx = buildCommandContext(data,signal,update,terminalDialog);
    if (data.mode === "json" || data.mode === "print") {
        handlerContexts.set(ctx, new Proxy(ctx, {get(target, key, receiver) {
            if (printDisposed) throw Error(STALE_CONTEXT_MESSAGE);
            return Reflect.get(target, key, receiver);
        }}));
    }
    const active = extensionContext.getStore();
    if (active) Object.assign(active,{ctx,update,sessionData:data});
    flushLateEntries(active, data);
    return ctx;
}
function buildCommandContext(data, signal, update, terminalDialog) {
    if (data.mode==="tui") publishWorkingStyle(data.thinkingLevel ?? "off");
    const rpc = data.mode === "rpc";
    // Pi wraps only the RPC and TUI UI contexts. Print and JSON sessions use a
    // no-op UI context, so their dialogs do not emit ui_prompt_start/end.
    const uiPrompt = (kind, title, run) =>
        rpc || data.mode === "tui" ? withUIPrompt(kind, title, run) : run();
    const leafId = () => Object.hasOwn(data,"leafId") ? data.leafId : data.entries.at(-1)?.id ?? null;
    const updateDraft = (text, paste) => {
        if (rpc) return uiRequest("set_editor_text",{text});
        // waitForIdle refreshes data.editorDraft, so always read the current
        // snapshot instead of the one captured when the command started.
        const draft = data.editorDraft;
        if (!draft) return;
        if (paste) text=text.replace(/\x1b\[(\d+);5u/g,(match,code)=>{
            const cp=Number(code);
            return ((cp>=65 && cp<=90) || (cp>=97 && cp<=122)) ? String.fromCharCode(cp & 31) : match;
        });
        text = text.replace(/\r\n?/g,"\n").replace(/\t/g,"    ");
        if (paste) {
            text = text.replace(/[\x00-\x09\x0b-\x1f]/g,"");
            if (/^[/~.]/.test(text) && /[a-zA-Z0-9_]$/.test(draft.before)) text=" "+text;
            draft.before+=text;
        } else {
            draft.before=text;
            draft.after="";
        }
        if(editorComponent && data.mode==="tui")editorComponent.setText(draft.before+draft.after);
        uiRequest("set_editor_text",{text,paste});
    };
    const uiRequest = (method, fields, id = randomUUID()) => update({type:"extension_ui_request",id,method,...fields});
    const dialog = (method, fields, opts = {}) => {
        const fallback = method === "confirm" ? false : undefined;
        const terminal = data.mode === "tui";
        if ((!rpc && !terminal) || signal.aborted || opts.signal?.aborted) return Promise.resolve(fallback);
        return new Promise(resolve => {
            const id = randomUUID();
            let timer;
            const finish = result => {
                dialogs.delete(id);
                if (terminal) terminalDialog({id,closed:true});
                clearTimeout(timer);
                signal.removeEventListener("abort", cancel);
                opts.signal?.removeEventListener("abort", cancel);
                resolve(result);
            };
            const cancel = () => finish(fallback);
            dialogs.set(id, r => finish(r.cancelled ? fallback : (method === "confirm" ? r.confirmed ?? false : r.value)));
            signal.addEventListener("abort", cancel, {once:true});
            opts.signal?.addEventListener("abort", cancel, {once:true});
            if (opts.timeout) timer = setTimeout(cancel, opts.timeout);
            const sent = terminal
                ? terminalDialog({id,method,...fields,timeout:opts.timeout,externalEditor:data.externalEditor,busy:data.busy === true})
                : uiRequest(method, {...fields,timeout:opts.timeout}, id);
            if (sent === false) {
                if (terminal) terminalNotice(`An extension wanted to ask "${plain(fields.title)}" after its handler had returned. Dialogs open only while a handler runs.`,"warning");
                finish(fallback);
            }
        });
    };
    return {
        cwd:process.cwd(),mode:data.mode,hasUI:rpc || data.mode==="tui",
        get model(){
            return (extensionContext.getStore()?.selectedModel ??
                (rpc ? requireRuntime().model ?? data.model : data.model)) ?? undefined;
        },
        modelRegistry:contextModelRegistry,
        get scopedModels(){return structuredClone(scopedModels);},
        get thinkingLevel(){return runtimeState?.thinkingLevel ?? data.thinkingLevel;},
        get signal(){return data.busy ? signal : undefined;},
        shutdown:()=>{if(rpc || data.mode==="tui") update({type:"extension_shutdown"});},
        abort:()=>{if(data.busy) update({type:"extension_abort"});},
        isIdle:()=>!data.busy, hasPendingMessages:()=>data.pending, isProjectTrusted:()=>data.trusted,
        getSystemPrompt:()=>data.systemPrompt,
        getContextUsage:()=>structuredClone(data.projection.usage ?? undefined),
        waitForIdle:async()=>{
            const {requestId} = extensionContext.getStore() ?? {};
            if (requestId !== undefined) assertActive(requestId);
            if ((!rpc && data.mode !== "tui") || signal.aborted) return;
            const id=randomUUID();
            const snapshot=await new Promise(resolve=>{
                const finish=reply=>{
                    dialogs.delete(id);
                    signal.removeEventListener("abort",cancel);
                    resolve(reply.value);
                };
                const cancel=()=>finish({});
                dialogs.set(id,finish);
                signal.addEventListener("abort",cancel,{once:true});
                update({type:"wait_for_idle",id});
            });
            if (snapshot) Object.assign(data,snapshot);
        },
        compact:options=>extensionCompact(options,signal,update,terminalDialog),
        sessionManager:{
            getCwd:()=>process.cwd(),getSessionId:()=>data.header.id,getSessionFile:()=>data.file ? path.resolve(data.file) : undefined,
            getSessionDir:()=>data.file ? path.dirname(path.resolve(data.file)) : "",
            getTree:()=>sessionTree(data),
            getLabel:id=>Object.hasOwn(data.labels,id) ? data.labels[id].label : undefined,
            buildContextEntries:()=>structuredClone(projectionEntries(data).map(entry=>entry.sourceEntry)),
            buildSessionProjection:()=>projectSession(data),
            buildSessionContext:()=>{
                const {messages,thinkingLevel,model}=projectSession(data);
                return {messages,thinkingLevel,model};
            },
            getHeader:()=>structuredClone(data.header),getEntries:()=>structuredClone(data.entries),
            getLeafId:leafId,getLeafEntry:()=>structuredClone(data.entries.findLast(e=>e.id===leafId())),
            getEntry:id=>structuredClone(data.entries.findLast(e=>e.id===id)),
            getSessionName:()=>(rpc ? requireRuntime().sessionName : data.sessionName) ?? undefined,
            getBranch:fromId=>{
                const byId = new Map(data.entries.map(entry => [entry.id, entry]));
                const branch = [];
                let id = fromId ?? leafId();
                while (id && byId.has(id)) {
                    const entry = byId.get(id);
                    byId.delete(id);
                    branch.push(entry);
                    id = entry.parentId;
                }
                return structuredClone(branch.reverse());
            }
        },
        ui:{
            get theme(){return themeApi.theme;},
            ...(data.mode === "tui" ? {
                onTerminalInput:addTerminalInputListener,
                setEditorComponent:factory=>{
                    const value=replaceEditor(factory,data);
                    const draft=data.editorDraft;
                    if(draft && draft.before+draft.after!==value)updateDraft(value,false);
                },
                getEditorComponent:()=>editorFactory,
                setWorkingMessage:message=>write(JSON.stringify({workingStatus:{message:message ?? null}})+"\n"),
                setWorkingVisible:visible=>write(JSON.stringify({workingStatus:{visible}})+"\n"),
                setWorkingIndicator:indicator=>write(JSON.stringify({workingStatus:{indicator:indicator ?? null}})+"\n"),
                addAutocompleteProvider:registerCompletion,
                setHeader:factory=>setTerminalHeader(factory,data),
                setFooter:factory=>setTerminalFooter(factory,data),
                setHiddenThinkingLabel:label=>write(JSON.stringify({hiddenThinkingLabel:label ?? null})+"\n"),
                getToolsExpanded:()=>toolsExpanded,
                setToolsExpanded:expanded=>{
                    updateToolsExpanded(!!expanded);
                    write(JSON.stringify({toolsExpanded:!!expanded})+"\n");
                },
                getAllThemes:themeApi.getAllThemes,
                getTheme:themeApi.getTheme,
                setTheme:themeApi.setTheme
            } : {
                ...noninteractiveControls,
                setTheme(){return {success:false,error:rpc ? "Theme switching not supported in RPC mode" : "UI not available"};}
            }),
            custom:(factory,options)=>uiPrompt("custom",undefined,()=>data.mode==="tui"
                ? customUi.show({id:randomUUID(),factory,options,theme:themeApi.theme,
                    terminal:data.terminalSize ?? widgetTerminal,signal,send:terminalDialog,bindings:componentBindings,
                    matchesKey:componentTools.matchesKey,truncateToWidth:componentTools.truncateToWidth})
                : Promise.resolve()),
            notify:(message,notifyType)=>{
                if(rpc) uiRequest("notify",{message,notifyType});
                else if(data.mode==="tui") terminalNotice(message,notifyType,update);
            },
            select:(title,options,opts)=>uiPrompt("select",title,()=>dialog("select",{title,options},opts)),
            input:(title,placeholder,opts)=>uiPrompt("input",title,()=>dialog("input",{title,placeholder},opts)),
            confirm:(title,message,opts)=>uiPrompt("confirm",title,()=>dialog("confirm",{title,message},opts)),
            editor:(title,prefill)=>uiPrompt("editor",title,()=>dialog("editor",{title,prefill})),
            setStatus:(statusKey,statusText)=>{
                if(rpc) uiRequest("setStatus",{statusKey,statusText});
                if(data.mode==="tui") {
                    if(statusText === undefined) terminalStatuses.delete(statusKey);
                    else terminalStatuses.set(statusKey,statusText);
                    publishWidgets();
                }
            },
            setWidget:(widgetKey,widgetLines,opts)=>{
                if(data.mode==="tui")return setTerminalWidget(widgetKey,widgetLines,opts,data);
                if (rpc && (widgetLines === undefined || Array.isArray(widgetLines)))
                    uiRequest("setWidget",{widgetKey,widgetLines,widgetPlacement:opts?.placement});
            },
            setTitle:title=>{if(rpc || data.mode==="tui") uiRequest("setTitle",{title});},
            pasteToEditor:text=>updateDraft(text,true),
            setEditorText:text=>updateDraft(text,false),
            getEditorText:()=>data.mode==="tui" && editorComponent ? editorComponent.getText() : data.editorDraft ? data.editorDraft.before+data.editorDraft.after : ""
        }
    };
}

function sessionOptionParts(options, allowSetup = true) {
    const {setup,withSession,...wire}=options ?? {};
    if (withSession !== undefined && typeof withSession !== "function") throw TypeError("withSession must be a function");
    if (allowSetup && setup !== undefined && typeof setup !== "function") throw TypeError("setup must be a function");
    if (withSession) wire.withSession = true;
    return {wire,setup:allowSetup ? setup : undefined,withSession};
}

function addReplacedSessionMethods(ctx, data, signal, update, terminalDialog) {
    ctx.sendMessage = async (message, options) => {
        const {requestId} = extensionContext.getStore() ?? {};
        assertActive(requestId);
        await registryOperation("session.sendMessage",message,options,{busy:false});
    };
    ctx.sendUserMessage = async (content, options) => {
        const {requestId} = extensionContext.getStore() ?? {};
        assertActive(requestId);
        await registryOperation("session.sendUserMessage",content,options,{busy:false});
    };
    addCommandContextMethods(ctx,data,signal,update,terminalDialog);
}

function applyReplacementResult(result, options, signal, update, terminalDialog) {
    if (!result || result.__piStale !== true) return result;
    const context = result.__piSessionContext;
    staleMessage = STALE_CONTEXT_MESSAGE;
    const clean = {...result};
    delete clean.__piStale;
    delete clean.__piSessionContext;
    delete clean.__piWithSession;
    return (async () => {
        if (!context) return clean;
        const active = extensionContext.getStore();
        const previous = active && {ctx:active.ctx,update:active.update,sessionData:active.sessionData};
        const ctx = buildCommandContext(context,signal,update,terminalDialog);
        addReplacedSessionMethods(ctx,context,signal,update,terminalDialog);
        if (active) Object.assign(active,{ctx,update,sessionData:context,allowStale:true});
        try {
            if (options?.setup) await options.setup(ctx.sessionManager);
            if (options?.withSession) await options.withSession(ctx);
        } finally {
            if (active) {
                Object.assign(active,previous);
                active.allowStale = false;
            }
        }
        return clean;
    })();
}

function normalizeCompactionResult(result) {
    if (!result || typeof result !== "object") return result;
    if (!Object.hasOwn(result, "usage")) result.usage = undefined;
    if (!Object.hasOwn(result, "details")) result.details = undefined;
    return result;
}

function extensionCompact(options, signal, update, terminalDialog) {
    const {requestId} = extensionContext.getStore() ?? {};
    assertActive(requestId);
    const {onComplete,onError,...wire}=options ?? {};
    void registryOperation("session.compact",wire).then(
        result => onComplete?.(normalizeCompactionResult(result)),
        error => onError?.(error));
}

const systemPromptOptionsCache = new WeakMap();
function normalizeSystemPromptOptions(options) {
    options ??= {};
    const defaults = {
        selectedTools:["read","bash","edit","write"],toolSnippets:{},toolGuidelines:{},promptGuidelines:[],
        appendSystemPrompt:"",sections:{},contextFiles:[],skills:[],
    };
    for (const [key,value] of Object.entries(defaults)) {
        if (options[key] === undefined || options[key] === null) options[key] = structuredClone(value);
    }
    for (const key of ["customPrompt","forceSystemPrompt"]) {
        if (!Object.hasOwn(options,key)) options[key] = undefined;
    }
    options.cwd ??= process.cwd();
    return options;
}

function addCommandContextMethods(ctx, data, signal, update, terminalDialog) {
    ctx.compact = options => extensionCompact(options,signal,update,terminalDialog);
    ctx.getSystemPromptOptions = () => {
        const {requestId} = extensionContext.getStore() ?? {};
        assertActive(requestId);
        let options = systemPromptOptionsCache.get(data);
        if (!options) {
            options = normalizeSystemPromptOptions(structuredClone(data.systemPromptOptions ?? {}));
            systemPromptOptionsCache.set(data,options);
        }
        return options;
    };
    ctx.newSession = async (options = {}) => {
        const {wire,setup,withSession} = sessionOptionParts(options);
        const result = await registryOperation("session.newSession",wire);
        return applyReplacementResult(result,{setup,withSession},signal,update,terminalDialog);
    };
    ctx.fork = async (entryId, options = {}) => {
        const {wire,withSession} = sessionOptionParts(options,false);
        const result = await registryOperation("session.fork",entryId,wire);
        const replaced = await applyReplacementResult(result,{withSession},signal,update,terminalDialog);
        return {cancelled:replaced.cancelled === true};
    };
    ctx.navigateTree = async (targetId, options = {}) => {
        const result = await registryOperation("session.navigateTree",targetId,options);
        if (result?.__piSessionContext) Object.assign(data,result.__piSessionContext);
        return {cancelled:result?.cancelled === true};
    };
    ctx.switchSession = async (sessionPath, options = {}) => {
        const {wire,withSession} = sessionOptionParts(options,false);
        const result = await registryOperation("session.switchSession",sessionPath,wire);
        return applyReplacementResult(result,{withSession},signal,update,terminalDialog);
    };
    ctx.reload = async () => {
        const result = await registryOperation("session.reload");
        await applyReplacementResult(result,{},signal,update,terminalDialog);
    };
}

async function userBash(event, ctx, update, signal, command) {
    for (const {path, handler} of hooks.get("user_bash") ?? []) {
        let operations;
        try {
            const decision = await handler(event, ctx);
            if (decision === undefined) continue;
            const result = decision?.result;
            operations = decision?.operations;
            if (operations === undefined && result && typeof result === "object"
                && typeof result.output === "string" && "exitCode" in result
                && (result.exitCode === undefined || typeof result.exitCode === "number")
                && typeof result.cancelled === "boolean" && typeof result.truncated === "boolean"
                && (result.fullOutputPath === undefined || typeof result.fullOutputPath === "string")) {
                return {result};
            }
            if (result !== undefined || !operations || typeof operations !== "object" || typeof operations.exec !== "function") {
                throw Error("Invalid user_bash handler result: return undefined for local execution or exactly one valid { operations } or { result } object");
            }
        } catch (err) {
            reportError(path, event.type, err, ctx, update);
            throw err;
        }
        if (ctx.mode === "tui") update({bashStarted:true});
        const onData = bytes => update({bashData:Buffer.from(bytes).toString("base64")});
        try {
            const result = await operations.exec(command, event.cwd, {onData, signal});
            return {executed:true, exitCode:result.exitCode ?? undefined};
        } catch (err) {
            if (signal.aborted) return {executed:true};
            throw err;
        }
    }
    return null;
}

async function interceptInput(event, ctx, update) {
    let {text,images} = event;
    for (const {path,handler} of hooks.get("input") ?? []) {
        try {
            const reply = await handler({...event,text,images},ctx);
            if (reply?.action === "handled") return {action:"handled"};
            if (reply?.action === "transform") {
                text = reply.text;
                images = reply.images ?? images;
            }
        } catch (err) {
            reportError(path,"input",err,ctx,update);
        }
    }
    return {action:"continue",text,images};
}

async function validateToolInput(tool, name, args) {
    const {validateToolArguments} = await import(validationUrl);
    const prepared = tool.prepareArguments ? tool.prepareArguments(args) : args;
    return validateToolArguments(tool, {name, arguments:prepared});
}

function keepsUsageObject(api) {
    return ["anthropic-messages", "bedrock-converse-stream", "mistral-conversations"].includes(api);
}

function applyProviderFields(live, previous, next, project = (_key, value) => structuredClone(value)) {
    for (const key of Object.keys(previous)) if (!Object.hasOwn(next, key)) delete live[key];
    for (const [key, value] of Object.entries(next)) {
        if (!isDeepStrictEqual(previous[key], value)) live[key] = project(key, value);
    }
    return live;
}

function updateAssistantPartial(state, next) {
    if (!state) {
        const live = structuredClone(next);
        return {provider:next, live, slots:live.content.slice(), chatContent:live.content, frames:new Map()};
    }
    const {provider:previous, live} = state;
    applyProviderFields(live, previous, next, (key, value) => {
        // Extensions see the same content array and existing blocks on later events.
        if (key === "content" && Array.isArray(live.content)) {
            const content = next.api === "openai-completions" ? state.chatContent : live.content;
            for (const [i, block] of value.entries()) {
                const old = previous.content[i];
                const target = state.slots[i];
                if (old && target && old.type === block?.type) {
                    applyProviderFields(target, old, block, (field, nextValue) => {
                        if ((field === "text" || field === "thinking") && typeof old[field] === "string" &&
                            typeof nextValue === "string" && nextValue.startsWith(old[field])) {
                            return target[field] + nextValue.slice(old[field].length);
                        }
                        return structuredClone(nextValue);
                    });
                } else if (!isDeepStrictEqual(old, block)) {
                    const replacement = structuredClone(block);
                    const position = content.indexOf(target);
                    if (!old) content.push(replacement);
                    else if (position !== -1) content[position] = replacement;
                    state.slots[i] = replacement;
                }
            }
            for (const block of state.slots.splice(value.length)) {
                const position = content.indexOf(block);
                if (position !== -1) content.splice(position, 1);
            }
            return live.content;
        }
        if (key === "usage" && keepsUsageObject(next.api) && previous.usage && live.usage) {
            return applyProviderFields(live.usage, previous.usage, value, (field, amount) => {
                if (field === "cost" && previous.usage.cost && live.usage.cost) {
                    return applyProviderFields(live.usage.cost, previous.usage.cost, amount);
                }
                return structuredClone(amount);
            });
        }
        return structuredClone(value);
    });
    state.provider = next;
    return state;
}

function captureAssistantFrames(state, frames, sweepStart) {
    const content = state.provider.api === "openai-completions" ? state.chatContent : state.live.content;
    const reparsesToolArguments = state.provider.api === "anthropic-messages" ||
        state.provider.api === "mistral-conversations" || state.provider.api === "bedrock-converse-stream";
    const project = (event, block) => {
        if (!Number.isInteger(event.contentIndex)) return event;
        const providerBlock = state.provider.content[event.contentIndex];
        event.contentIndex = content.indexOf(block);
        if (block && reparsesToolArguments &&
            (event.type === "toolcall_delta" || event.type === "toolcall_end")) {
            // These adapters replace the arguments on every delta and on close.
            block.arguments = structuredClone(providerBlock.arguments);
        }
        const field = event.type === "text_end" ? "text" : event.type === "thinking_end" ? "thinking" : undefined;
        if (field && typeof block?.[field] === "string" && block[field] !== providerBlock?.[field]) event.content = block[field];
        if (event.type === "toolcall_start") {
            delete event.id;
            delete event.toolName;
        }
        if (event.type === "toolcall_end" && block) event.toolCall = block;
        return event;
    };
    const regularCount = sweepStart ?? frames.length;
    for (const {id, event} of frames.slice(0, regularCount)) {
        state.frames.set(id, [project(event, state.slots[event.contentIndex])]);
    }
    const closing = frames.slice(regularCount);
    if (closing.length === 0) return;
    const byBlock = new Map();
    for (const {event} of closing) {
        const block = state.slots[event.contentIndex];
        if (!byBlock.has(block)) byBlock.set(block, []);
        byBlock.get(block).push(project(event, block));
    }
    const closed = [];
    for (const block of content) {
        const known = byBlock.get(block);
        if (known) closed.push(...known);
        else {
            const contentIndex = content.indexOf(block);
            if (block.type === "text" || block.type === "thinking") {
                closed.push({type:block.type+"_end",contentIndex,content:block[block.type]});
            } else if (block.type === "toolCall") {
                block.arguments = {};
                closed.push({type:"toolcall_end",contentIndex,toolCall:block});
            }
        }
    }
    for (const [index, {id}] of closing.entries()) {
        const end = index === closing.length - 1 ? closed.length : index + 1;
        state.frames.set(id, closed.slice(index, end));
    }
}

function assistantPartialEdits(state, finalMessage) {
    if (!state) return null;
    const {live} = updateAssistantPartial(state, finalMessage);
    return {
        set:Object.fromEntries(Object.entries(live).filter(([key, value]) => !isDeepStrictEqual(finalMessage[key], value))),
        remove:Object.keys(finalMessage).filter(key => live[key] === undefined),
    };
}

async function emitMessageUpdate(message, assistantMessageEvent, ctx, update) {
    for (const {path, handler} of hooks.get("message_update") ?? []) {
        try {
            await handler({type:"message_update",message,assistantMessageEvent}, ctx);
        } catch (err) {
            reportError(path, "message_update", err, ctx, update);
        }
    }
}

// The tools `ctx.executeTool()` can run on behalf of a tool: extension tools of this
// host, and metadata for the built-in and MCP tools the agent runs itself.
function callableTools(entries) {
    if (!Array.isArray(entries)) return [];
    return entries.filter(entry => typeof entry?.name === "string").map(entry => {
        const tool = tools.get(entry.name);
        if (tool) return tool;
        return {
            name:entry.name,
            label:typeof entry.label === "string" ? entry.label : entry.name,
            description:entry.description ?? "",
            parameters:entry.parameters ?? {type:"object",properties:{}},
        };
    });
}

// Run a nested tool through the agent so it gets validation, hooks, permissions and
// `tool_execution_*` events with `parentToolCallId`. Resolves with the outcome the
// agent reports; tool failures come back as `isError: true` instead of rejecting.
function executeNestedTool(callerId, defaultSignal, send, name, args, options = {}, isEntered = () => false) {
    const callId = String(++nextNestedCall);
    const custom = options.signal !== undefined && options.signal !== defaultSignal;
    const signal = options.signal ?? defaultSignal;
    return new Promise(resolve => {
        const pending = {resolve, onUpdate:options.onUpdate, cancel:undefined};
        nestedToolCalls.set(callId, pending);
        if (custom && signal) {
            const cancel = () => send({nestedToolCancel:{callId}});
            if (signal.aborted) cancel();
            else signal.addEventListener("abort", cancel, {once:true});
            pending.cancel = () => signal.removeEventListener("abort", cancel);
        }
        const dispatch = () => send({nestedToolCall:{callId,name,args,customSignal:custom,aborted:signal?.aborted === true}});
        // Pi's bridge handles a nested call on a later turn. In a synchronous entry
        // the call must still be recorded before the entry acknowledges, but in an
        // async continuation a following progress update belongs to the same turn
        // and must be written first.
        if (isEntered()) queueMicrotask(dispatch);
        else dispatch();
    });
}

function installNestedTools(ctx, request, defaultSignal, send, isEntered = () => false) {
    Object.defineProperties(ctx, {
        tools:{get() { return callableTools(request.callableTools); }},
        executeTool:{value:(name, args, options) =>
            executeNestedTool(request.id, defaultSignal, send, name, args, options, isEntered)},
    });
}

async function handle(request) {
    const {requestId} = request;
    if (request.op === "faux_result") {
        const pending = fauxOperations.get(request.id);
        if (pending) {
            fauxOperations.delete(request.id);
            clearTimeout(pending.timer);
            if (request.error !== undefined) pending.reject(Error(request.error));
            else pending.resolve(request);
        }
        return;
    }
    if (request.op === "model_operation_hook") { await runModelHook(request); return; }
    if (request.op === "model_operation_hook_read") {
        await modelHookStreams.get(request.hookId)?.read();
        return;
    }
    if (request.op === "model_operation_hook_cancel") {
        modelHookControllers.get(request.hookId)?.controller.abort();
        modelHookStreams.get(request.hookId)?.controller.abort();
        return;
    }
    if (request.op === "model_registry") { updateModelRegistry(request.snapshot); return; }
    if (request.op === "codex_websocket_stats") {
        const session = typeof request.session === "string" && request.session ? request.session : null;
        if (session && request.stats && typeof request.stats === "object")
            codexWebSocketDebugStats.set(session, request.stats);
        return;
    }
    if (request.op === "model_operation_result") {
        const operation = modelOperations.get(request.operationId);
        if (operation) {
            if (request.result?.__piPending === true) return;
            modelOperations.delete(request.operationId);
            operation.cleanup();
            if (request.error !== undefined) operation.reject(Error(request.error));
            else operation.resolve(request.result);
        }
        return;
    }
    if (request.op === "model_operation_event") {
        modelOperations.get(request.operationId)?.onEvent?.(request.event, request.arguments, request.toolCall);
        return;
    }
    if (request.op === "nested_tool_result") {
        const pending = nestedToolCalls.get(request.callId);
        if (pending) {
            nestedToolCalls.delete(request.callId);
            pending.cancel?.();
            pending.resolve(request.outcome);
        }
        return;
    }
    if (request.op === "nested_tool_update") {
        const pending = nestedToolCalls.get(request.callId);
        if (pending?.onUpdate) {
            try { pending.onUpdate(request.partialResult); }
            catch (error) { console.error("Extension nested tool update handler:", error?.message ?? error); }
        }
        return;
    }
    if (request.op === "tool_ensure_result") {
        const pending = managedToolRequests.get(request.ensureId);
        managedToolRequests.delete(request.ensureId);
        pending?.resolve(request.path ?? null);
        return;
    }
    if (request.op === "ping") {
        write(JSON.stringify({requestId,result:true}) + "\n");
        return;
    }
    extensionContext.getStore().requestId = requestId;
    extensionContext.getStore().sessionActions = request.sessionActions === true;
    const send = message => write(JSON.stringify({requestId,...message}) + "\n");
    if (request.op === "dispose_print_context") {
        printDisposed = true;
        staleMessage = STALE_CONTEXT_MESSAGE;
        return;
    }
    if (request.op === "preflight_dispatched") {
        // Let immediately resolved hooks publish their replies before the
        // agent begins inference. A pending promise can finish on a later turn.
        setImmediate(() => send({result:true}));
        return;
    }
    if (request.op === "keyboard_protocol") {
        componentTools?.setKittyProtocolActive(request.active);
        return;
    }
    if(request.op==="working_frame"){
        try {updateEmbeddedWorking(request);} catch(error) {
            embeddedWorking=undefined;
            write(JSON.stringify({workingStatus:{embedded:false}})+"\n");
            console.error("Extension editor working indicator:",error?.message ?? error);
        }
        return;
    }
    if(request.op==="custom_ui_event"){customUi.event(request);return;}
    if(request.op==="completion_base") {
        if(completionRequest?.id===request.id) {
            const pending=completionRequest.delegates.get(request.token);
            completionRequest.delegates.delete(request.token);
            pending?.resolve(request.result);
        }
        return;
    }
    if(request.op === "completion_query"){await queryCompletion(request);return;}
    if(request.op === "completion_cancel"){cancelCompletion(request.id);return;}
    if(request.op === "footer_provider_count"){footerProviderCount=request.count;if(customFooter)scheduleWidgets();return;}
    if (request.op === "widget_resize") {resizeWidgets(request.columns,request.rows);return;}
    if (request.op === "runtime_catalog") {
        catalog = {builtins:request.builtins,allowed:request.allowed && new Set(request.allowed),excluded:new Set(request.excluded)};
        return;
    }
    if (request.op === "tools_expanded") {updateToolsExpanded(request.expanded);return;}
    if (request.op === "runtime_state") { runtimeState = Object.assign(runtimeState ?? {}, request.fields); return; }
    if (request.op === "mcp_catalog_patch") {
        // A patch may replace an older catalog for the same server: the full
        // catalog can still list the previous connection's tools while a
        // replacement is in flight, and an awaiting hook must see the new ones.
        // Names the replacement dropped stay registered (hidden) in the full
        // catalog, so entries are merged by name instead of by namespace.
        // Generations order the patch against the full catalog, so a stale
        // handshake never overwrites a newer catalog or `list_changed` refresh.
        runtimeState = runtimeState ?? {};
        runtimeState.mcpToolInfo = runtimeState.mcpToolInfo ?? {};
        runtimeState.mcpGeneration = runtimeState.mcpGeneration ?? {};
        const generation = request.generation ?? -1;
        // Equal means the full catalog already installed this generation (or a
        // later registry inherited its high-water mark), so the patch is either
        // redundant or belongs to a discarded session. Only a strictly newer
        // handshake may add or overwrite entries.
        if (generation <= (runtimeState.mcpGeneration[request.server] ?? -1)) return;
        const knownNames = new Set(Object.keys(runtimeState.mcpToolInfo));
        for (const [name, info] of Object.entries(request.mcpToolInfo)) {
            // An entry without a namespace is a shared resource helper; the full
            // catalog owns it once it has installed it.
            if (!info?.namespace?.name && knownNames.has(name)) continue;
            runtimeState.mcpToolInfo[name] = info;
        }
        if (request.server) runtimeState.mcpGeneration[request.server] = generation;
        return;
    }
    if (request.op === "release_context") { requestContexts.delete(request.contextId); return; }
    if (request.op === "assistant_partial") {
        const context = requestContexts.get(request.contextId);
        if (context) {
            const state = updateAssistantPartial(context.assistantPartial, request.partial);
            for (const index of request.replacedArguments ?? []) {
                const block = state.slots[index];
                if (block) block.arguments = structuredClone(state.provider.content[index].arguments);
            }
            captureAssistantFrames(state, request.frames, request.chatSweepStart);
            context.assistantPartial = state;
        }
        return;
    }
    if (request.op === "abort") { controllers.get(requestId)?.abort(); return; }
    if (request.op === "provider_ready") { providerResumes.get(requestId)?.(request.pending); return; }
    if (request.op === "ui_response") { dialogs.get(request.reply.id)?.(request.reply); return; }
    if (request.op === "resource_commands") {
        sessionCommands = [...(sessionCommandList ?? []), ...request.commands.map(command =>
            sessionLlamaCommand && command.sourceInfo?.path === "builtin:llama.cpp"
                ? {...command, name:sessionLlamaCommand}
                : command
        )];
        return;
    }
    if (request.op === "add_themes") { themeApi.addThemes(request.themes); return; }
    if (request.op === "terminal_capabilities") {
        globalThis[Symbol.for("typo.terminal-capabilities")] = request.capabilities;
        componentTools?.setHostTerminalCapabilities?.(request.capabilities);
        return;
    }
    try {
        if(request.op==="editor_event"){
            send({result:editorEvent(request)});
        } else if(request.op==="completion_apply"){
            send({result:applyCompletion(request)});
        } else if (request.op === "initialize") {
            const active = new AbortController();
            if (request.aborted) active.abort();
            controllers.set(requestId,active);
            try { send({result:await initialize(request)}); }
            finally { controllers.delete(requestId); }
        } else if (request.op === "bind_core") {
            send({result:bindPendingProviders()});
        } else if (request.op === "provider_state") {
            send({result:providerState()});
        } else if (request.op === "report_extensions") {
            const extensions = request.registrations ? reportExtensions.map(({path}) => {
                const registration = loadedFactories.get(path);
                return {
                    path, commands: [...registration.localCommands.values()].map(command => [...commands].find(([, known]) => known === command)?.[0] ?? command.name), tools: [...registration.registered.keys()],
                    handlers: registration.listeners.map(([name]) => name), shortcuts: [...registration.localShortcuts.keys()],
                    flags: [...registration.localFlags.keys()], markdownTransformer: typeof registration.markdownTransformer === "function",
                    messageRenderers: [...registration.localMessages.keys()], entryRenderers: [...registration.localEntries.keys()],
                };
            }) : reportExtensions;
            send({result:{extensions,errors:reportExtensionErrors}});
        } else if (request.op === "terminal_input") {
            const data = request.data;
            // Pi splits ordinary keyboard input by UTF-16 code unit. Keep
            // bracketed paste atomic and reconstruct a scalar after the hooks.
            const index = data.startsWith("\x1b") ? 1 : 0;
            const split = data.length === index + 2 && data.codePointAt(index) > 0xffff;
            const result = split
                ? handleTerminalInput(data.slice(0, index + 1)) + handleTerminalInput(data.slice(index + 1))
                : handleTerminalInput(data);
            send({result:result.toWellFormed()});
        } else if (request.op === "clear_widgets") {
            terminalInputListeners.clear();
            inputListenerCount();
            clearWidgets(); send({result:true});
        } else if (request.op === "validate_tool") {
            send({result:await validateToolInput(tools.get(request.name), request.name, request.args)});
        } else if (request.op === "transform_markdown") {
            let markdown = request.markdown;
            for (const transform of markdownTransformers) {
                try {
                    const result = transform(markdown, request.context);
                    if (typeof result === "string") markdown = result;
                } catch {
                    // Pi continues the chain with the last successful result.
                }
            }
            send({result:markdown});
        } else if (request.op === "render_custom") {
            const {item,expanded,width,outputPad} = request;
            const message = item.role === "custom";
            const renderer = (message ? messageRenderers : entryRenderers).get(item.customType);
            let result;
            const defaultBox = body => {
                const box = new componentTools.Box(1, 1, text => themeApi.theme.bg("customMessageBg", text));
                box.addChild(new componentTools.Text(body, 0, 0));
                return box.render(width).map(safeRendererLine).join("\n");
            };
            try {
                const component = renderer?.(item, message ? {expanded,outputPad} : {expanded}, themeApi.theme);
                if (component) result = component.render(width).map(safeRendererLine).join("\n");
                else if (message) {
                    const content = typeof item.content === "string" ? item.content :
                        (Array.isArray(item.content) ? item.content : []).filter(block => block?.type === "text").map(block => block.text).join("\n");
                    const label = themeApi.theme.fg("customMessageLabel", `\x1b[1m[${item.customType}]\x1b[22m`);
                    const box = new componentTools.Box(1, 1, text => themeApi.theme.bg("customMessageBg", text));
                    box.addChild(new componentTools.Text(label, 0, 0));
                    box.addChild(new componentTools.Spacer(1));
                    box.addChild(new componentTools.Text(themeApi.theme.fg("customMessageText", content), 0, 0));
                    result = box.render(width).map(safeRendererLine).join("\n");
                }
            } catch (error) {
                if (message) {
                    const label = themeApi.theme.fg("customMessageLabel", `\x1b[1m[${item.customType}]\x1b[22m`);
                    const text = typeof item.content === "string" ? item.content :
                        (Array.isArray(item.content) ? item.content : []).filter(block => block?.type === "text").map(block => block.text).join("\n");
                    const box = new componentTools.Box(1, 1, value => themeApi.theme.bg("customMessageBg", value));
                    box.addChild(new componentTools.Text(label, 0, 0));
                    box.addChild(new componentTools.Spacer(1));
                    box.addChild(new componentTools.Text(themeApi.theme.fg("customMessageText", text), 0, 0));
                    result = box.render(width).map(safeRendererLine).join("\n");
                } else {
                    result = defaultBox(themeApi.theme.fg("error", `[${item.customType}] renderer failed: ${error?.message ?? error}`));
                }
            }
            if (result !== undefined) result = "\n" + result;
            send({result:result ?? null});
        } else if (request.op === "render_export_tools") {
            send({result: renderExportTools(request.entries, {
                getToolDefinition: name => tools.get(name),
                theme: themeApi.theme,
                cwd: request.cwd,
            })});
        } else if (request.op === "render_tools") {
            const result=Object.create(null);
            if(request.items[0]?.saved){
                const activeIds=new Set(request.items.map(item=>item.id));
                for(const id of toolRenderState.keys()) if(!activeIds.has(id)) toolRenderState.delete(id);
            }
            for(const item of request.items) result[item.id]=renderTool(item,request.display);
            send({result});
        } else if (request.op === "retain_context") {
            requestContexts.set(requestId,request.context);
            send({result:requestId});
        } else if (request.op === "finish_assistant_partial") {
            const partial = requestContexts.get(request.contextId)?.assistantPartial;
            send({result:assistantPartialEdits(partial, request.message)});
        } else if (request.op === "set_flags") {
            for (const [name,value] of request.values) flagValues.set(name,value);
            send({result:true});
        } else {
            const active = new AbortController();
            if (request.aborted) active.abort();
            controllers.set(requestId, active);
            if (request.sessionActions === true) liveSessionStores.add(extensionContext.getStore());
            if ((request.context || request.contextId) && pendingProviderRefreshes.size && !active.signal.aborted) {
                await refreshPendingProviders(undefined, active.signal);
            }
            // `false`: the handler has returned, so nobody reads this request any more.
            const terminalDialog = dialog => controllers.has(requestId) && void send({terminalDialog:dialog});
            const update = partial => controllers.has(requestId) && void send({update:partial});
            if (request.op === "prepare_loadout") {
                send({result:prepareToolLoadout(request.declared, request.context, update)});
                return;
            }
            if (request.op === "virtual_route") {
                const routeRequest = {...request.routeRequest, signal:active.signal};
                const {provider,id} = routeRequest.model;
                const registered = virtualModels.get(virtualKey(provider,id));
                if (!registered) throw Error(`Virtual model ${provider}/${id} is not registered.`);
                const ctx = commandContext(request.context,active.signal,update,terminalDialog);
                delete ctx.waitForIdle;
                const {model,thinkingLevel,state} = await registered.definition.route(routeRequest,ctx);
                const result = {model,thinkingLevel};
                if (routeRequest.reason !== "direct" && state !== undefined && state !== request.routeRequest.state) result.state = state;
                send({result});
                return;
            }
            if (["oauth_login","oauth_refresh","oauth_key","oauth_models"].includes(request.op)) {
                const oauth=providers.get(request.provider)?.oauth;
                if (!oauth) throw Error("OAuth provider is no longer registered");
                if (request.op === "oauth_key") { send({result:await oauth.getApiKey(request.credential)}); return; }
                if (request.op === "oauth_models") { send({result:await oauth.modifyModels(request.models, request.credential)}); return; }
                const stopped = new Promise(resolve=>{
                    if (active.signal.aborted) resolve(null);
                    else active.signal.addEventListener("abort",()=>resolve(null),{once:true});
                });
                if (request.op === "oauth_refresh") {
                    const value=await Promise.race([oauth.refreshToken(request.credential,active.signal),stopped]);
                    if (!value || active.signal.aborted) throw Error("OAuth refresh cancelled");
                    send({result:{...value,type:"oauth"}}); return;
                }
                const {ui}=commandContext({mode:"tui"},active.signal,update,terminalDialog);
                const notice=(text)=>update({notice:String(text)});
                const prompt=async(p)=>{
                    while (!active.signal.aborted) {
                        const answer=await ui.input(p.message,p.placeholder);
                        if (answer===undefined) break;
                        if (p.allowEmpty || answer.trim()) return answer;
                    }
                    active.abort();
                    throw Error("Login cancelled");
                };
                const callbacks={
                    signal:active.signal,
                    onAuth:({url,instructions})=>notice([url,instructions].filter(Boolean).join("\n")),
                    onDeviceCode:info=>notice([info.verificationUriComplete ?? info.verificationUri,info.userCode,info.instructions].filter(Boolean).join("\n")),
                    onProgress:notice, onPrompt:prompt,
                    onManualCodeInput:()=>prompt({message:"Paste the authorization code"}),
                    onSelect:async p=>{
                        const labels=p.options.map(o=>o.label);
                        const label=await ui.select(p.message,labels);
                        if (label===undefined) {active.abort();throw Error("Login cancelled");}
                        return p.options[labels.indexOf(label)].id;
                    }
                };
                try {
                    const value=await Promise.race([oauth.login(callbacks),stopped]);
                    send({result:value && !active.signal.aborted ? {...value,type:"oauth"} : null});
                } catch (err) { if (!active.signal.aborted) throw err; send({result:null}); }
                finally {active.abort();}
                return;
            }
            if (request.op === "provider_stream") {
                const config = providers.get(request.model.provider);
                if (!config?.streamSimple || config.api !== request.model.api) throw Error("Custom provider stream is no longer registered");
                const observer = requestContexts.get(request.messageUpdateContextId);
                const options = {...request.options, signal:active.signal};
                const response = config.streamSimple(request.model, {messages:request.messages}, options);
                const iterator = response[Symbol.asyncIterator]();
                // Wake an uncooperative iterator on cancellation while giving a provider
                // which observes its signal time to flush its own error event.
                let timer, interrupt;
                const abort = () => {
                    timer = setTimeout(()=>interrupt?.(Error("Request was aborted")),200);
                };
                if (active.signal.aborted) abort();
                else active.signal.addEventListener("abort",abort,{once:true});
                const wait = operation => new Promise((resolve,reject)=>{
                    interrupt = reject;
                    Promise.resolve(operation).then(resolve,reject);
                });
                const ready = frame => {
                    const resume = new Promise(resolve=>providerResumes.set(requestId,resolve));
                    update({...frame,streamId:requestId});
                    return wait(resume);
                };
                try {
                    let started = false;
                    while (true) {
                        const {done,value:event} = await wait(iterator.next());
                        if (done) { send({result:await wait(response.result())}); return; }
                        if (event.type === "done" || event.type === "error") {
                            send({result:event.type === "done" ? event.message : event.error}); return;
                        }
                        if (event.type === "start") {
                            if (started) throw Error("Custom provider emitted more than one start");
                            started = true;
                            await ready(event);
                        } else if (started) {
                            if (!observer) {
                                update(event);
                                continue;
                            }
                            const message = {...event.partial};
                            const pending = await ready({type:"provider_hook_ready"});
                            const hookUpdate = event => update({type:"provider_hook_update",event});
                            const ctx = commandContext({...observer,pending},active.signal,hookUpdate,terminalDialog);
                            delete ctx.waitForIdle;
                            await wait(emitMessageUpdate(message,event,ctx,hookUpdate));
                            update({...event,partial:{...event.partial,usage:message.usage}});
                        }
                    }
                } finally {
                    providerResumes.delete(requestId);
                    clearTimeout(timer);
                    active.signal.removeEventListener("abort",abort);
                    interrupt = undefined;
                    if (iterator.return) Promise.resolve(iterator.return()).catch(()=>{});
                }
            }
            if (request.op === "project_trust") {
                const {mode,hasUI} = request;
                const {select,confirm,input} = commandContext({mode:hasUI ? "tui" : "print"}, active.signal, update, terminalDialog).ui;
                const notify = message => { if (mode !== "tui") console.error(message); };
                const cwd = process.cwd();
                const ctx = {cwd,mode,hasUI,ui:{select,confirm,input,notify}};
                let decision = null;
                for (const {handler,path} of hooks.get("project_trust") ?? []) {
                    try {
                        const result = await handler({type:"project_trust",cwd},ctx);
                        if (!result || result.trusted === "undecided") continue;
                        decision = result;
                        break;
                    } catch (err) {
                        console.error('Extension "' + path + '" project_trust error: ' + plain(err?.message ?? err));
                    }
                }
                send({result:decision});
                return;
            }
            if (request.op === "flush_entries") {
                // Writes waiting late `appendEntry` calls before an in-place restart.
                commandContext(request.context,active.signal,update,terminalDialog);
                send({result:true});
                return;
            }
            if (request.op === "lifecycle" || request.op === "notification") {
                if (request.op === "notification") queueMicrotask(()=>update({type:"notification_started"}));
                const data = request.context ?? requestContexts.get(request.contextId);
                if (request.contextId !== undefined) data.pending=request.pending;
                const ctx = commandContext(data,active.signal,update,terminalDialog);
                delete ctx.waitForIdle;
                const event = request.event;
                if (event.type === "resources_discover") {
                    const skillPaths = [], promptPaths = [], themePaths = [];
                    for (const {path: extensionPath, handler} of hooks.get("resources_discover") ?? []) {
                        try {
                            const result = await handler(event, ctx);
                            if (result?.skillPaths?.length)
                                skillPaths.push(...result.skillPaths.map(path => ({path, extensionPath})));
                            if (result?.promptPaths?.length)
                                promptPaths.push(...result.promptPaths.map(path => ({path, extensionPath})));
                            if (result?.themePaths?.length)
                                themePaths.push(...result.themePaths.map(path => ({path, extensionPath})));
                        } catch (err) {
                            reportError(extensionPath, "resources_discover", err, ctx, update);
                        }
                    }
                    send({result:{skillPaths,promptPaths,themePaths}});
                    return;
                }
                if (event.type === "input" && !Object.hasOwn(event, "streamingBehavior")) event.streamingBehavior = undefined;
                if (event.type === "session_tree") {
                    if (!Object.hasOwn(event, "summaryEntry")) event.summaryEntry = undefined;
                    if (!Object.hasOwn(event, "fromExtension")) event.fromExtension = undefined;
                }
                if (event.type === "session_before_tree") {
                    for (const key of ["customInstructions", "replaceInstructions", "label"]) {
                        if (!Object.hasOwn(event.preparation, key)) event.preparation[key] = undefined;
                    }
                }
                if (event.type === "session_before_compact") {
                    if (!Object.hasOwn(event, "customInstructions")) event.customInstructions = undefined;
                    if (!Object.hasOwn(event.preparation, "previousSummary")) event.preparation.previousSummary = undefined;
                }
                if (event.type === "session_compact") {
                    for (const key of ["usage", "details"]) {
                        if (!Object.hasOwn(event.compactionEntry, key)) event.compactionEntry[key] = undefined;
                    }
                }
                if (event.type === "message_update") {
                    const {live:partial, frames} = data.assistantPartial;
                    const {captureId} = event;
                    const captured = frames.get(captureId);
                    frames.delete(captureId);
                    for (const frame of captured) {
                        const message = {...event.message,content:partial.content};
                        if (keepsUsageObject(partial.api)) message.usage = partial.usage;
                        frame.partial = partial;
                        await emitMessageUpdate(message, frame, ctx, update);
                        const {partial: _partial, ...wire} = frame;
                        if (wire.type === "toolcall_start") {
                            const toolCall = partial.content[wire.contentIndex];
                            if (toolCall?.type !== "toolCall") throw Error(`toolcall_start content at index ${wire.contentIndex} is not a tool call`);
                            wire.id = toolCall.id;
                            wire.toolName = toolCall.name;
                        }
                        update({type:"message_update",usage:message.usage,assistantMessageEvent:wire});
                    }
                    send({result:null});
                    return;
                }
                const bedrockPayload = event.type === "before_provider_request" && ctx.model?.api === "bedrock-converse-stream";
                if (bedrockPayload) convertBedrockBlobs(event.payload, value => Uint8Array.from(Buffer.from(value,"base64")));
                // Pi builds these keys into every openai-completions payload, even
                // when their values are undefined. JSON.stringify drops undefined
                // on the way back to Rust, so the wire request stays unchanged.
                if (event.type === "before_provider_request" && ctx.model?.api === "openai-completions" && event.payload && typeof event.payload === "object") {
                    for (const key of ["prompt_cache_key","prompt_cache_retention"]) {
                        if (!Object.hasOwn(event.payload, key)) event.payload[key] = undefined;
                    }
                }
                if(event.type==="session_before_tree" || event.type==="session_before_compact") event.signal=active.signal;
                if(event.type==="session_before_compact"){
                    const ops=event.preparation.fileOps;
                    for(const key of ["read","written","edited"]) ops[key]=new Set(ops[key]);
                }
                if (event.type === "user_bash") {
                    send({result:await userBash(event,ctx,update,active.signal,data.shellCommand)});
                    return;
                }
                if (event.type === "context") {
                    send({result:await transformContext(event,data,ctx,update)});
                    return;
                }
                if (event.type === "before_agent_start") {
                    const systemPromptOptions = event.systemPromptOptions;
                    for (const key of ["customPrompt", "forceSystemPrompt"]) {
                        if (!Object.hasOwn(systemPromptOptions, key)) systemPromptOptions[key] = undefined;
                    }
                    if (!Object.hasOwn(systemPromptOptions, "appendSystemPrompt")) systemPromptOptions.appendSystemPrompt = "";
                    if (!Object.hasOwn(systemPromptOptions, "contextFiles")) systemPromptOptions.contextFiles = [];
                    if (!Object.hasOwn(systemPromptOptions, "skills")) systemPromptOptions.skills = [];
                    const initial = [...systemPromptOptions.selectedTools];
                    const allowed = new Set(event.availableTools);
                    extensionContext.getStore().promptLoadout = allowed;
                    const normalize = names => [...new Set(names)].filter(name => allowed.has(name));
                    const tag = (name, text) => `<${name}>\n${text}\n</${name}>`;
                    const renderSections = () => {
                        const {customPrompt, appendSystemPrompt, contextFiles, skills, cwd} = systemPromptOptions;
                        const sections = {preamble:customPrompt || event.baseSections.preamble};
                        const selected = normalize(systemPromptOptions.selectedTools);
                        if (!customPrompt) {
                            const tools = selected.filter(name => systemPromptOptions.toolSnippets[name])
                                .map(name => `- ${name}: ${systemPromptOptions.toolSnippets[name]}`);
                            sections.tools = tag("tools", (tools.join("\n") || "(none)") +
                                "\n\nIn addition to the tools above, you may have access to other custom tools depending on the project.");
                            const rules = [];
                            if (!selected.some(name => ["grep", "find", "ls"].includes(name))) {
                                if (selected.includes("bash") && selected.includes("powershell"))
                                    rules.push("Use bash or PowerShell for file operations like listing, searching, and finding files");
                                else if (selected.includes("powershell"))
                                    rules.push("Use PowerShell for file operations like listing, searching, and finding files");
                                else if (selected.includes("bash"))
                                    rules.push("Use bash for file operations like ls, rg, find");
                            }
                            for (const name of selected) rules.push(...(systemPromptOptions.toolGuidelines[name] ?? []));
                            rules.push(...systemPromptOptions.promptGuidelines, "Be concise in your responses", "Show file paths clearly when working with files",
                                // Typo's additions after Pi's rules; mirrors TYPO_RULES in system_prompt.rs.
                                "When you fix a bug, look for the same pattern in related and sibling code and fix it there too before you finish",
                                "When you write or change text a user will read (error messages, help, prompts), make it actionable: say what went wrong and what the user can do next, with a concrete example when one helps",
                                "In your final message, claim only what you verified");
                            sections.rules = tag("rules", [...new Set(rules.map(rule => rule.trim()).filter(Boolean))].map(rule => "- " + rule).join("\n"));
                            sections.docs = event.baseSections.docs;
                        }
                        if (appendSystemPrompt) sections.addendum = tag("addendum", appendSystemPrompt);
                        if (contextFiles.length) {
                            const files = contextFiles.map(file =>
                                `<project_instructions path="${file.path}">\n${file.content}\n</project_instructions>`);
                            sections.project_context = tag("project_context",
                                ["Project-specific instructions and guidelines:", ...files].join("\n\n"));
                        }
                        const skillList = promptSkillList(skills, selected);
                        if (skillList) sections.skills = tag("skills", skillList);
                        sections.cwd = tag("cwd", cwd.replaceAll("\\", "/"));
                        if (event.baseSections.mcp_servers) sections.mcp_servers = event.baseSections.mcp_servers;
                        for (const [name,text] of Object.entries(systemPromptOptions.sections)) {
                            if (name === "preamble" || !/^[a-z][a-z0-9_-]*$/.test(name))
                                throw Error("Invalid system prompt section name: " + name);
                            if (text) sections[name] = tag(name, text);
                        }
                        return sections;
                    };
                    const render = () => systemPromptOptions.forceSystemPrompt ?? Object.values(renderSections()).join("\n\n");
                    ctx.getSystemPrompt = render;
                    const messages = [];
                    for (const {path,handler} of [...(hooks.get(event.type) ?? [])]) {
                        try {
                            const result = await handler({
                                type:event.type, prompt:event.prompt, images:event.images, systemPromptOptions,
                                get systemPrompt(){ return render(); },
                            },ctx);
                            if (result?.message) messages.push(result.message);
                            if (typeof result?.systemPrompt === "string") systemPromptOptions.forceSystemPrompt = result.systemPrompt;
                        } catch (err) {
                            reportError(path,event.type,err,ctx,update);
                        }
                    }
                    if (initial.length === systemPromptOptions.selectedTools.length &&
                        initial.every((name,index) => name === systemPromptOptions.selectedTools[index])) {
                        systemPromptOptions.selectedTools = [...runtimeState.activeTools];
                    }
                    systemPromptOptions.selectedTools = normalize(systemPromptOptions.selectedTools);
                    runtimeState.activeTools = systemPromptOptions.selectedTools;
                    delete extensionContext.getStore().promptLoadout;
                    send({result:{messages,systemPrompt:systemPromptOptions.forceSystemPrompt,sections:renderSections(),selectedTools:systemPromptOptions.selectedTools}});
                    return;
                }
                if (event.type === "agent_before_settle" || event.type === "turn_end") {
                    const listeners = hooks.get(event.type);
                    const {handler,path} = listeners[event.handlerIndex];
                    const more = event.handlerIndex + 1 < listeners.length;
                    delete event.handlerIndex;
                    const entries = event.entries, previousContinue = event.continue;
                    try {
                        const result = await handler(event,ctx);
                        send({result:{entries:result?.entries === undefined ? entries : result.entries,continue:result?.continue === undefined ? previousContinue : result.continue,more,path}});
                    } catch (err) {
                        reportError(path,event.type,err,ctx,update);
                        send({result:{entries,continue:previousContinue,more,path}});
                    }
                    return;
                }
                let replacement;
                for (const {path,handler} of [...(hooks.get(event.type) ?? [])]) {
                    try {
                        const result = await finishedInTime(event.type, handler({...event},ctx));
                        if ((event.type === "session_before_switch" || event.type === "session_before_fork" || event.type === "session_before_tree" || event.type === "session_before_compact") && result) {
                            replacement = result;
                            if (result.cancel) break;
                        }
                        if (event.type === "cache_warming_decision" && ["warm","stop"].includes(result?.action)) {
                            event.action=result.action;
                            replacement={action:result.action};
                        }
                        if (event.type === "before_provider_request" && result !== undefined) event.payload=result;
                        if (event.type === "message_end" && result?.message) {
                            if (result.message.role !== event.message.role)
                                throw Error("message_end handlers must return a message with the same role");
                            replacement = event.message = result.message;
                        }
                    }
                    catch (err) {
                        reportError(path,event.type,err,ctx,update);
                    }
                }
                if (event.type === "session_start") {
                    boundMcpMode = ctx.mode;
                    reportUnhandledMcpServers(ctx, update);
                }
                const promptRejections = extensionContext.getStore().promptRejections;
                if (promptRejections) await Promise.all(promptRejections);
                let result=replacement ?? null;
                if (event.type === "before_provider_request") {
                    if (bedrockPayload) convertBedrockBlobs(event.payload, value => typeof value === "string" ? value : Buffer.from(value).toString("base64"));
                    result=event.payload;
                }
                if (event.type === "before_provider_headers") result=event.headers;
                send({result});
                return;
            }
            if (request.op === "input") {
                if (!Object.hasOwn(request.event, "streamingBehavior")) request.event.streamingBehavior = undefined;
                const ctx = commandContext(request.context, active.signal, update, terminalDialog);
                send({result:await interceptInput(request.event,ctx,update)});
                return;
            }
            if (request.op === "shortcut") {
                const shortcut = shortcuts.get(request.key);
                const ctx = commandContext(request.context, active.signal, update, terminalDialog);
                delete ctx.waitForIdle;
                try { await shortcut.handler(ctx); }
                catch (err) { reportError(shortcut.path,"shortcut",err,ctx,update); }
                send({result:true}); return;
            }
            if (request.op === "command") {
                const ctx = commandContext(request.context, active.signal, update, terminalDialog);
                addCommandContextMethods(ctx,request.context,active.signal,update,terminalDialog);
                try {
                    const completion = commands.get(request.name).handler(request.args,ctx);
                    if (ctx.mode === "rpc") update({type:"rpc_command_dispatched"});
                    await completion;
                }
                catch(err) {
                    const message = err instanceof Error ? err.message : String(err);
                    if (ctx.mode==="rpc") update({type:"extension_error",extensionPath:"command:"+request.name,event:"command",error:message});
                    else if (ctx.mode==="tui") terminalNotice(`Extension command /${request.name}: ${plain(message)}`,"error",update);
                    else console.error("Extension command /" + request.name + ": " + plain(message));
                }
                send({result:true}); return;
            }
            const tool = tools.get(request.name);
            const ctx = commandContext(request.context, active.signal, update, terminalDialog);
            delete ctx.waitForIdle;
            if (request.op === "event") {
                send({result:await emit(request.event, ctx, update)});
                return;
            }
            const display=request.context.toolDisplay;
            let entered=false;
            installNestedTools(ctx, request, active.signal, send, () => entered);
            let lastResult, refreshHandle;
            const report=partialResult=>{
                lastResult=partialResult;
                const rendered=display ? renderTool({name:request.name,id:request.id,args:request.args,result:partialResult,partial:true},display) : undefined;
                update({partialResult,rendered});
            };
            const component=display && toolRenderState.get(request.id);
            if(component) component.refresh=()=>{
                if(!refreshHandle) refreshHandle=setImmediate(()=>{
                    refreshHandle=undefined;
                    if(lastResult) report(lastResult);
                });
            };
            let result;
            // Pi invokes every tool entry in call order and lets its synchronous prefix run
            // before the next entry starts. Acknowledge that point so the Rust scheduler can
            // order later dispatches the same way; the frame follows any synchronous
            // progress frames the entry emitted.
            const enter=()=>{if(!entered){entered=true;send({entered:true});}};
            try {
                if (!request.validated) {
                    request.args = await validateToolInput(tool, request.name, request.args);
                }
                const pending = tool.execute(request.id, request.args, active.signal, report, ctx);
                enter();
                result=await pending;
            }
            finally {
                enter();
                if(component) delete component.refresh;
                if(refreshHandle) clearImmediate(refreshHandle);
            }
            if (!Array.isArray(result?.content)) throw Error(`Extension tool result must contain content: "${request.name}" must return { content: [{ type: "text", text }] }`);
            send({result});
        }
    } catch (error) {
        send({error:error?.message ?? String(error)});
    } finally {
        controllers.delete(requestId);
        liveSessionStores.delete(extensionContext.getStore());
        for (const [id,pending] of managedToolRequests) {
            if (pending.requestId !== requestId) continue;
            managedToolRequests.delete(id);
            pending.resolve(null);
        }
        for (const [id,operation] of modelOperations) {
            if (operation.requestId !== requestId) continue;
            // Compaction is fire-and-forget: ctx.compact() returns before its
            // callbacks run, so let it finish after the originating hook returns.
            if (operation.name === "session.compact") continue;
            // Rust answers an append before it reads this request's result, so
            // wait for the real outcome instead of reporting a false failure. If
            // no answer comes in 30 s (Rust abandoned the request, or a slow
            // listener holds it), stop waiting without reporting either way.
            if (operation.name === "session.appendEntry") {
                setTimeout(() => {
                    if (modelOperations.get(id) !== operation) return;
                    modelOperations.delete(id);
                    operation.cleanup();
                    operation.resolve(undefined);
                }, 30000).unref();
                continue;
            }
            modelOperations.delete(id);
            operation.cleanup();
            operation.reject(Error("Extension context is no longer active"));
        }
        for (const [id,hook] of modelHookControllers) {
            if (hook.operationId !== undefined && !modelOperations.has(hook.operationId)) hook.controller.abort();
        }
        for (const [id,stream] of modelHookStreams) {
            if (stream.operationId !== undefined && !modelOperations.has(stream.operationId)) stream.controller.abort();
        }
    }
}

// Nothing else runs until a `session_start` handler returns, and Typo cannot quit until a
// `session_shutdown` one does, so both have a time limit. A question to the user stops the clock.
const HANDLER_SECONDS = {session_start:30, session_shutdown:10};
function finishedInTime(event, pending) {
    const seconds = HANDLER_SECONDS[event];
    if (!seconds || typeof pending?.then !== "function") return pending;
    return new Promise((resolve, reject) => {
        let left = seconds * 4;
        const timer = setInterval(() => {
            if (uiPromptDepth > 0 || --left > 0) return;
            clearInterval(timer);
            reject(Error(`the ${event} handler did not finish in ${seconds} seconds, so Typo went on without it`));
        }, 250);
        pending.then(value => { clearInterval(timer); resolve(value); }, error => { clearInterval(timer); reject(error); });
    });
}

// A timer or watcher that throws must not take every other extension with it.
// Rejections from `handle` itself arrive here too.
function logUncaught(error) {
    try {
        const path = [...activeExtensions].find(path => errorLine(path,error));
        if (path) rememberExtensionError(path,error);
        if (sessionMode === "tui") terminalNotice(`Extension error${path ? ` (${path}:${errorLine(path,error)})` : ""}: ${plain(String(error?.message ?? error))}`,"error");
        else console.error("Extension error:", error?.stack ?? error);
    } catch {}
}
process.on("uncaughtException", logUncaught);
process.on("unhandledRejection", logUncaught);
// Frames end at "\n" only. `readline` also splits at U+2028 and U+2029, which
// JSON carries unescaped inside strings.
const partialLine = [];
process.stdin.setEncoding("utf8");
process.stdin.on("data", chunk => {
    let start = 0;
    for (let end; (end = chunk.indexOf("\n", start)) >= 0; start = end + 1) {
        partialLine.push(chunk.slice(start, end));
        const line = partialLine.splice(0).join("");
        try { extensionContext.run({},()=>handle(JSON.parse(line))); }
        catch (error) { logUncaught(error); }
    }
    if (start < chunk.length) partialLine.push(chunk.slice(start));
});
// Typo is done with the host: it closed the pipe, died or sent SIGTERM. A live timer would
// otherwise keep Node running.
let stopping = false;
function stopHost(leave) {
    if (stopping) return;
    stopping = true;
    if (execChildren.size === 0) leave();
    for (const child of execChildren) child.kill("SIGTERM");
    setTimeout(() => {
        for (const child of execChildren) child.kill("SIGKILL");
        leave();
    }, 500);
}
// Answer SIGTERM by dying of SIGKILL: a Node that exits by itself first puts the terminal back as
// it found it, which would take Typo's screen out of raw mode under it.
process.on("SIGTERM", () => stopHost(() => process.kill(process.pid, "SIGKILL")));
const inputClosed = () => stopHost(() => process.exit(0));
process.stdin.on("end", inputClosed).on("close", inputClosed);

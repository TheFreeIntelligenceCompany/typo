// The component and its return value stay in the extension's JS realm.
const active = new Map();
export function event(frame) {
    for (const id of frame.ids ?? [frame.id]) active.get(id)?.(frame);
}

const defaults = {
    "app.interrupt": "escape",
    "app.suspend": "ctrl+z",
    "app.model.cycleBackward": "shift+ctrl+p",
    "app.message.followUp": "alt+enter",
    "app.message.dequeue": "alt+up",
    "app.clipboard.pasteImage": "ctrl+v",
    "app.tree.foldOrUp": process.platform==="darwin" ? ["alt+left","ctrl+left"] : ["ctrl+left","alt+left"],
    "app.tree.unfoldOrDown": process.platform==="darwin" ? ["alt+right","ctrl+right"] : ["ctrl+right","alt+right"],
    "app.clear": "ctrl+c",
    "app.exit": "ctrl+d",
    "app.thinking.cycle": "shift+tab",
    "app.thinking.save": "ctrl+s",
    "app.model.cycleForward": "ctrl+p",
    "app.model.select": "ctrl+l",
    "app.tools.expand": "ctrl+o",
    "app.thinking.toggle": "ctrl+t",
    "app.session.toggleNamedFilter": "ctrl+n",
    "app.editor.external": "ctrl+g",
    "app.message.copy": "ctrl+x",
    "app.session.new": [],
    "app.session.tree": [],
    "app.session.fork": [],
    "app.session.resume": [],
    "app.tree.editLabel": "shift+l",
    "app.tree.toggleLabelTimestamp": "shift+t",
    "app.session.togglePath": "ctrl+p",
    "app.session.toggleSort": "ctrl+s",
    "app.session.rename": "ctrl+r",
    "app.session.delete": "ctrl+d",
    "app.session.deleteNoninvasive": "ctrl+backspace",
    "app.models.save": "ctrl+s",
    "app.models.enableAll": "ctrl+a",
    "app.models.clearAll": "ctrl+x",
    "app.models.toggleProvider": "ctrl+p",
    "app.models.reorderUp": "alt+up",
    "app.models.reorderDown": "alt+down",
    "app.tree.filter.default": "ctrl+d",
    "app.tree.filter.noTools": "ctrl+t",
    "app.tree.filter.userOnly": "ctrl+u",
    "app.tree.filter.labeledOnly": "ctrl+l",
    "app.tree.filter.all": "ctrl+a",
    "app.tree.filter.cycleForward": "ctrl+o",
    "app.tree.filter.cycleBackward": "shift+ctrl+o",
    "tui.editor.cursorUp": "up",
    "tui.editor.cursorDown": "down",
    "tui.editor.historyPrevious": [],
    "tui.editor.historyNext": [],
    "tui.editor.cursorLeft": ["left", "ctrl+b"],
    "tui.editor.cursorRight": ["right", "ctrl+f"],
    "tui.editor.cursorWordLeft": ["alt+left", "ctrl+left", "alt+b"],
    "tui.editor.cursorWordRight": ["alt+right", "ctrl+right", "alt+f"],
    "tui.editor.cursorLineStart": ["home", "ctrl+home", "ctrl+a"],
    "tui.editor.cursorLineEnd": ["end", "ctrl+end", "ctrl+e"],
    "tui.editor.jumpForward": "ctrl+]",
    "tui.editor.jumpBackward": "ctrl+alt+]",
    "tui.editor.pageUp": ["pageUp", "ctrl+pageUp"],
    "tui.editor.pageDown": ["pageDown", "ctrl+pageDown"],
    "tui.editor.deleteCharBackward": "backspace",
    "tui.editor.deleteCharForward": ["delete", "ctrl+d"],
    "tui.editor.deleteWordBackward": ["ctrl+w", "alt+backspace"],
    "tui.editor.deleteWordForward": ["alt+d", "alt+delete"],
    "tui.editor.deleteToLineStart": "ctrl+u",
    "tui.editor.deleteToLineEnd": "ctrl+k",
    "tui.editor.yank": "ctrl+y",
    "tui.editor.yankPop": "alt+y",
    "tui.editor.undo": "ctrl+-",
    "tui.input.newLine": ["shift+enter", "ctrl+j"],
    "tui.input.submit": "enter",
    "tui.input.tab": "tab",
    "tui.input.copy": "ctrl+c",
    "tui.select.up": "up",
    "tui.select.down": "down",
    "tui.select.pageUp": "pageUp",
    "tui.select.pageDown": "pageDown",
    "tui.select.confirm": "enter",
    "tui.select.cancel": ["escape", "ctrl+c"],
    "tui.altScreen.pageUp": "pageUp",
    "tui.altScreen.pageDown": "pageDown",
    "tui.altScreen.halfPageUp": [],
    "tui.altScreen.halfPageDown": [],
    "tui.altScreen.lineUp": [],
    "tui.altScreen.lineDown": [],
    "tui.altScreen.previousPrompt": ["ctrl+shift+up", "ctrl+up"],
    "tui.altScreen.nextPrompt": ["ctrl+shift+down", "ctrl+down"],
    "tui.altScreen.search": "ctrl+shift+f",
    "tui.altScreen.searchNext": ["enter", "ctrl+g"],
    "tui.altScreen.searchPrevious": ["shift+enter", "ctrl+shift+g"],
    "tui.altScreen.searchClose": "escape",
    "tui.altScreen.top": "home",
    "tui.altScreen.bottom": "end"
};
const integer = value => Number.isFinite(value) ? Math.floor(value) : 0;
function size(value,total,fallback) {
    if(typeof value === "string" && /^\d+(\.\d+)?%$/.test(value)) return Math.floor(parseFloat(value)*total/100);
    return typeof value === "number" ? integer(value) : fallback;
}
function position(value, space, anchor, start, end) {
    const fallback = anchor.includes(start) ? 0 : anchor.includes(end) ? space : Math.floor(space/2);
    return size(value,space,fallback);
}

export function createKeybindings(bindings,matchesKey) {
    return {
    getKeys(action){const value=bindings?.[action] ?? defaults[action] ?? [];return Array.isArray(value) ? [...value] : [value];},
    getDefinition(action){if(action in defaults)return {defaultKeys:structuredClone(defaults[action])};},
    getUserBindings(){return structuredClone(bindings ?? {});},
    setUserBindings(value){bindings={...value};},
    getResolvedBindings(){return structuredClone({...defaults,...bindings});},
    getConflicts(){
        const claims=new Map();
        for(const id of Object.keys(bindings ?? {})){
            if(!(id in defaults)) continue;
            for(const key of new Set(this.getKeys(id))) {
                if(!claims.has(key)) claims.set(key,[]);
                claims.get(key).push(id);
            }
        }
        return [...claims].filter(([,ids])=>ids.length>1).map(([key,keybindings])=>({key,keybindings}));
    },
    matches(data,action){return this.getKeys(action).some(key=>matchesKey(data,key));}
};
}

export function show({id,factory,options={},theme,terminal,signal,send,safeLine,bindings,matchesKey,truncateToWidth}) {
    return new Promise((resolve,reject)=>{
        const dimensions={...terminal};
        let component, overlay={}, bounds, hidden=false, removed=false, focused=true, closed=false, queued=false;
        function finish(value,error) {
            if(closed) return;
            closed=true;
            active.delete(id);
            signal.removeEventListener("abort",abort);
            send({id,method:"custom",closed:true});
            try { component?.dispose?.(); } catch {}
            if(arguments.length>1) reject(error); else resolve(value);
        }
        const abort=()=>finish();
        function render() {
            queued=false;
            if(closed || !component) return;
            try {
                const {columns,rows}=dimensions;
                const margin=side=>Math.max(0,integer(typeof overlay.margin === "number" ? overlay.margin : overlay.margin?.[side]));
                const left=margin("left"), top=margin("top");
                const availableWidth=Math.max(1,columns-left-margin("right"));
                const availableHeight=Math.max(1,rows-top-margin("bottom"));
                const width=Math.min(availableWidth,Math.max(1,integer(overlay.minWidth),size(overlay.width,columns,options.overlay ? 80 : columns)));
                const visible=!removed && !hidden && (!overlay.visible || overlay.visible(columns,rows));
                const lines=visible ? component.render(width).slice(0,Math.max(1,Math.min(availableHeight,size(overlay.maxHeight,rows,availableHeight))))
                    .map(line=>truncateToWidth(safeLine(line.replace(/[\r\n\t]/g," ")),width,"",true)) : [];
                const height=lines.length;
                const anchor=overlay.anchor ?? (options.overlay ? "center" : "bottom-left");
                const locate=(val,room,start,end,margin,offset)=>{
                    const relative=typeof val==="number" ? val-margin : position(val,room,anchor,start,end);
                    return margin+Math.max(0,Math.min(room,relative+integer(offset)));
                };
                bounds={width,height,col:locate(overlay.col,availableWidth-width,"left","right",left,overlay.offsetX),
                    row:locate(overlay.row,availableHeight-height,"top","bottom",top,overlay.offsetY)};
                send({id,method:"custom",...bounds,lines,focused:visible && focused});
                if(!visible) bounds=undefined;
            } catch(error) { finish(undefined,error); }
        }
        function requestRender() { if(!closed && !queued) { queued=true; setImmediate(render); } }
        function focus(value) {
            focused=value;
            if(component && "focused" in component) component.focused=value;
            requestRender();
        }
        const handle={
            hide(){removed=true;focus(false);},setHidden(value){hidden=value;focus(!hidden && !overlay.nonCapturing);},
            isHidden:()=>removed || hidden,focus:()=>focus(true),unfocus:()=>focus(false),
            isFocused:()=>!removed && !hidden && focused,getBounds:()=>bounds && {...bounds}
        };
        const keybindings=createKeybindings(bindings,matchesKey);
        active.set(id,frame=>{
            try {
                if(frame.kind==="resize") { Object.assign(dimensions,{columns:frame.columns,rows:frame.rows}); component?.invalidate?.(); }
                if(frame.kind==="input" && !removed && !hidden && focused) component?.handleInput?.(frame.data);
                if(frame.kind==="eof") finish();
                requestRender();
            } catch(error) { finish(undefined,error); }
        });
        if(signal.aborted) {abort();return;}
        signal.addEventListener("abort",abort,{once:true});
        (async()=>{
            const result=await factory({terminal:dimensions,requestRender,setFocus:target=>focus(target===component)},theme,keybindings,value=>finish(value));
            if(closed) return;
            component=result;
            if(options.overlay) overlay=(typeof options.overlayOptions==="function" ? options.overlayOptions() : options.overlayOptions) ?? {width:component.width};
            focus(!overlay.nonCapturing);
            render();
            if(options.overlay && !closed) options.onHandle?.(handle);
        })().catch(error=>finish(undefined,error));
    });
}

import {stripVTControlCharacters} from "node:util";

// Basic text components for extensions without a local pi-tui installation.
// The terminal wraps the resulting Unicode text to its actual column width.
const graphemeSegmenter = new Intl.Segmenter(undefined, {granularity:"grapheme"});
const cjkBreakRegex = /[\p{Script_Extensions=Han}\p{Script_Extensions=Hiragana}\p{Script_Extensions=Katakana}\p{Script_Extensions=Hangul}\p{Script_Extensions=Bopomofo}]/u;

function cellWidth(cluster) {
    if (cluster === "\t") return 3;
    if (/^[\p{Mark}\p{Control}\p{Format}]+$/u.test(cluster)) return 0;
    if (/\p{Extended_Pictographic}|\p{Regional_Indicator}/u.test(cluster)) return 2;
    const code=cluster.codePointAt(0);
    return code>=0x1100 && (code<=0x115f || (code>=0x2e80 && code<=0xa4cf)
        || (code>=0xac00 && code<=0xd7a3) || (code>=0xf900 && code<=0xfaff)
        || (code>=0xfe10 && code<=0xfe6f) || (code>=0xff01 && code<=0xff60)
        || (code>=0x20000 && code<=0x3fffd)) ? 2 : 1;
}
function isPrintableAscii(text) {
    for (let i=0;i<text.length;i++) {
        const code=text.charCodeAt(i);
        if (code<0x20 || code>0x7e) return false;
    }
    return true;
}
function ansiCodeLength(text,index) {
    if (text[index]!=="\x1b") return 0;
    const next=text[index+1];
    if (next==="[") {
        for (let i=index+2;i<text.length;i++) {
            const c=text[i];
            if (c>="0" && c<="9" || c===";" || c===":" || c==="?") continue;
            return c>="@" && c<="~" ? i-index+1 : 0;
        }
        return 0;
    }
    if (next==="]") {
        for (let i=index+2;i<text.length;i++) {
            if (text[i]==="\x07") return i-index+1;
            if (text[i]==="\x1b" && text[i+1]==="\\") return i-index+2;
        }
        return 0;
    }
    return 0;
}
function extractAnsiCode(text,index) {
    const length=ansiCodeLength(text,index);
    return length ? {code:text.slice(index,index+length),length} : null;
}
class AnsiTracker {
    constructor(){this.reset();}
    reset(){
        this.bold=this.dim=this.italic=this.underline=this.blink=this.inverse=this.hidden=this.strikethrough=false;
        this.fgColor=this.bgColor=null;
    }
    process(code) {
        if (!code.endsWith("m")) return;
        const match=code.match(/\x1b\[([\d;]*)m/);
        if (!match) return;
        const params=match[1];
        if (params==="" || params==="0") { this.reset(); return; }
        const parts=params.split(";");
        for (let i=0;i<parts.length;i++) {
            const n=Number.parseInt(parts[i],10);
            if (n===38 || n===48) {
                if (parts[i+1]==="5" && parts[i+2]!==undefined) {
                    const color=`${parts[i]};${parts[i+1]};${parts[i+2]}`;
                    if (n===38) this.fgColor=color; else this.bgColor=color;
                    i+=2; continue;
                }
                if (parts[i+1]==="2" && parts[i+4]!==undefined) {
                    const color=`${parts[i]};${parts[i+1]};${parts[i+2]};${parts[i+3]};${parts[i+4]}`;
                    if (n===38) this.fgColor=color; else this.bgColor=color;
                    i+=4; continue;
                }
            }
            switch (n) {
                case 0: this.reset(); break;
                case 1: this.bold=true; break;
                case 2: this.dim=true; break;
                case 3: this.italic=true; break;
                case 4: this.underline=true; break;
                case 5: this.blink=true; break;
                case 7: this.inverse=true; break;
                case 8: this.hidden=true; break;
                case 9: this.strikethrough=true; break;
                case 21: this.bold=false; break;
                case 22: this.bold=this.dim=false; break;
                case 23: this.italic=false; break;
                case 24: this.underline=false; break;
                case 25: this.blink=false; break;
                case 27: this.inverse=false; break;
                case 28: this.hidden=false; break;
                case 29: this.strikethrough=false; break;
                case 39: this.fgColor=null; break;
                case 49: this.bgColor=null; break;
                default:
                    if ((n>=30 && n<=37) || (n>=90 && n<=97)) this.fgColor=String(n);
                    else if ((n>=40 && n<=47) || (n>=100 && n<=107)) this.bgColor=String(n);
            }
        }
    }
    getActiveCodes() {
        const codes=[];
        if (this.bold) codes.push("1");
        if (this.dim) codes.push("2");
        if (this.italic) codes.push("3");
        if (this.underline) codes.push("4");
        if (this.blink) codes.push("5");
        if (this.inverse) codes.push("7");
        if (this.hidden) codes.push("8");
        if (this.strikethrough) codes.push("9");
        if (this.fgColor) codes.push(this.fgColor);
        if (this.bgColor) codes.push(this.bgColor);
        return codes.length ? `\x1b[${codes.join(";")}m` : "";
    }
    getLineEndReset(){return this.underline ? "\x1b[24m" : "";}
}
function updateTrackerFromText(text,tracker) {
    let i=text.indexOf("\x1b");
    while (i!==-1) {
        const length=ansiCodeLength(text,i);
        if (length) { tracker.process(text.slice(i,i+length)); i+=length; }
        else i++;
        i=text.indexOf("\x1b",i);
    }
}
function splitIntoTokensWithAnsi(text) {
    const tokens=[];
    let current="", pendingAnsi="", currentKind=null, i=0;
    const flush=()=>{if(current){tokens.push(current);current="";currentKind=null;}};
    while (i<text.length) {
        const ansi=extractAnsiCode(text,i);
        if (ansi) { pendingAnsi+=ansi.code; i+=ansi.length; continue; }
        let end=text.indexOf("\x1b",i+1);
        while (end!==-1 && ansiCodeLength(text,end)===0) end=text.indexOf("\x1b",end+1);
        if (end===-1) end=text.length;
        const chunk=text.slice(i,end);
        const ascii=isPrintableAscii(chunk);
        const pieces=ascii ? [...chunk] : [...graphemeSegmenter.segment(chunk)].map(x=>x.segment);
        for (const segment of pieces) {
            const segmentIsSpace=segment===" ";
            if (!ascii && !segmentIsSpace && cjkBreakRegex.test(segment)) {
                flush();
                tokens.push(pendingAnsi+segment);
                pendingAnsi="";
                continue;
            }
            const kind=segmentIsSpace ? "space" : "word";
            if (current && currentKind!==kind) flush();
            if (pendingAnsi) { current+=pendingAnsi; pendingAnsi=""; }
            currentKind=kind;
            current+=segment;
        }
        i=end;
    }
    if (pendingAnsi) {
        if (current) current+=pendingAnsi;
        else if (tokens.length) tokens[tokens.length-1]+=pendingAnsi;
        else current=pendingAnsi;
    }
    flush();
    return tokens;
}
function breakLongWord(word,width,tracker) {
    const lines=[];
    let currentLine=tracker.getActiveCodes(), currentWidth=0;
    let i=0;
    const segs=[];
    while (i<word.length) {
        const ansi=extractAnsiCode(word,i);
        if (ansi) { segs.push({type:"ansi",value:ansi.code}); i+=ansi.length; continue; }
        let end=i;
        while (end<word.length && !extractAnsiCode(word,end)) end++;
        for (const {segment} of graphemeSegmenter.segment(word.slice(i,end))) segs.push({type:"grapheme",value:segment});
        i=end;
    }
    for (const seg of segs) {
        if (seg.type==="ansi") { currentLine+=seg.value; tracker.process(seg.value); continue; }
        if (!seg.value) continue;
        const w=visibleWidth(seg.value);
        if (currentWidth+w>width) {
            currentLine+=tracker.getLineEndReset();
            lines.push(currentLine);
            currentLine=tracker.getActiveCodes();
            currentWidth=0;
        }
        currentLine+=seg.value;
        currentWidth+=w;
    }
    if (currentLine) lines.push(currentLine);
    return lines.length ? lines : [""];
}
function wrapSingleLine(line,width) {
    if (!line) return [""];
    if (visibleWidth(line)<=width) return [line];
    const wrapped=[], tracker=new AnsiTracker(), tokens=splitIntoTokensWithAnsi(line);
    let currentLine="", currentVisibleLength=0;
    for (const token of tokens) {
        const tokenWidth=visibleWidth(token), whitespace=token.trim()==="";
        if (tokenWidth>width && !whitespace) {
            if (currentLine) {
                currentLine+=tracker.getLineEndReset();
                wrapped.push(currentLine);
                currentLine=""; currentVisibleLength=0;
            }
            const broken=breakLongWord(token,width,tracker);
            for (let i=0;i<broken.length-1;i++) wrapped.push(broken[i]);
            currentLine=broken[broken.length-1];
            currentVisibleLength=visibleWidth(currentLine);
            continue;
        }
        const needed=currentVisibleLength+tokenWidth;
        if (needed>width && currentVisibleLength>0) {
            let lineToWrap=currentLine.trimEnd();
            lineToWrap+=tracker.getLineEndReset();
            wrapped.push(lineToWrap);
            if (whitespace) { currentLine=tracker.getActiveCodes(); currentVisibleLength=0; }
            else { currentLine=tracker.getActiveCodes()+token; currentVisibleLength=tokenWidth; }
        } else {
            currentLine+=token;
            currentVisibleLength+=tokenWidth;
        }
        updateTrackerFromText(token,tracker);
    }
    if (currentLine) wrapped.push(currentLine);
    return wrapped.length ? wrapped.map(line=>line.trimEnd()) : [""];
}
export function wrapTextWithAnsi(text,width) {
    if (!text) return [""];
    const inputLines=text.split(/\r\n|\r|\n/), result=[], tracker=new AnsiTracker();
    for (const inputLine of inputLines) {
        const prefix=result.length ? tracker.getActiveCodes() : "";
        result.push(...wrapSingleLine(prefix+inputLine,width));
        updateTrackerFromText(inputLine,tracker);
    }
    return result.length ? result : [""];
}
function truncateFragmentToWidth(text,maxWidth) {
    if (maxWidth<=0 || text.length===0) return {text:"",width:0};
    if (isPrintableAscii(text)) {
        const clipped=text.slice(0,maxWidth);
        return {text:clipped,width:clipped.length};
    }
    let result="", width=0;
    for (const {segment} of graphemeSegmenter.segment(text)) {
        const w=cellWidth(segment);
        if (width+w>maxWidth) break;
        result+=segment; width+=w;
    }
    return {text:result,width};
}
function finalizeTruncatedResult(prefix,prefixWidth,ellipsis,ellipsisWidth,maxWidth,pad) {
    const reset="\x1b[0m";
    const visible=prefixWidth+ellipsisWidth;
    const result=ellipsis.length ? `${prefix}${reset}${ellipsis}${reset}` : `${prefix}${reset}`;
    return pad ? result+" ".repeat(Math.max(0,maxWidth-visible)) : result;
}
export class Text {
    constructor(text="", paddingX=1, paddingY=1, customBgFn) {
        this.text=text;
        this.paddingX=paddingX;
        this.paddingY=paddingY;
        this.bg=customBgFn;
    }
    setText(text) { this.text=text; }
    setCustomBgFn(fn) { this.bg=fn; }
    invalidate() {}
    render(width) {
        if (!this.text || this.text.trim()==="") return [];
        const normalized=this.text.replace(/\t/g,"   ");
        const paddingX=Math.min(this.paddingX,Math.max(0,Math.floor((width-1)/2)));
        const contentWidth=Math.max(1,width-paddingX*2);
        const wrapped=wrapTextWithAnsi(normalized,contentWidth);
        const left=" ".repeat(paddingX), right=" ".repeat(paddingX);
        const contentLines=wrapped.map(line=>{
            const withMargins=left+line+right;
            if (this.bg) return applyBackgroundToLine(withMargins,width,this.bg);
            return withMargins+" ".repeat(Math.max(0,width-visibleWidth(withMargins)));
        });
        const emptyLine=" ".repeat(width);
        const empty=Array.from({length:this.paddingY},()=>this.bg?applyBackgroundToLine(emptyLine,width,this.bg):emptyLine);
        const result=[...empty,...contentLines,...empty];
        return result.length ? result : [""];
    }
}
export function applyBackgroundToLine(line,width,bgFn) {
    const padding=Math.max(0,width-visibleWidth(line));
    return bgFn(line+" ".repeat(padding));
}
export class Container {
    children = [];
    addChild(child) { this.children.push(child); }
    removeChild(child) { this.children = this.children.filter(item => item !== child); }
    clear() { this.children.length = 0; }
    invalidate() { for (const child of this.children) child.invalidate?.(); }
    render(width) { return this.children.flatMap(child => child.render(width)); }
}
export class Box extends Container {
    constructor(paddingX = 1, paddingY = 1, bgFn) {
        super();
        this.paddingX = paddingX;
        this.paddingY = paddingY;
        this.setBgFn(bgFn);
    }
    setBgFn(bgFn) { this.bgFn = bgFn; }
    removeChild(child) {
        const index = this.children.indexOf(child);
        if (index !== -1) this.children.splice(index, 1);
    }
    clear() { this.children = []; }
    render(width) {
        const contentWidth = Math.max(1, width - this.paddingX * 2);
        const lines = super.render(contentWidth);
        if (!lines.length) return [];
        const left = " ".repeat(this.paddingX);
        const padding = Array(this.paddingY).fill("");
        return [...padding, ...lines.map(line => left + line), ...padding].map(line => {
            const padded = line + " ".repeat(Math.max(0, width - visibleWidth(line)));
            return this.bgFn ? this.bgFn(padded) : padded;
        });
    }
    handleMouse(event) {
        const width = Math.max(1, event.width - this.paddingX * 2);
        const x = event.x - this.paddingX;
        let y = event.y - this.paddingY;
        if (y < 0 || x < 0 || x >= width) return;
        for (const component of this.children) {
            const height = component.render(width).length;
            if (y < height) {
                const result = component.handleMouse?.({...event, x, y, width, height});
                if (!result) return;
                if ("target" in result) {
                    return result.focus && component.handleInput ? {...result, focusTarget: component} : result;
                }
                if (!result.handled && !result.capture && !result.focus) return;
                return {
                    ...result,
                    handled: true,
                    ...(result.focus ? {focusTarget: component} : {}),
                    target: {component, originX: event.screenX - x, originY: event.screenY - y, width, height},
                };
            }
            y -= height;
        }
    }
}
export class Spacer {
    constructor(lines = 1) { this.lines = lines; }
    invalidate() {}
    render() { return Array(this.lines).fill(""); }
}

export function visibleWidth(text) {
    const clean=stripVTControlCharacters(text).replace(/\t/g,"   ");
    let total=0;
    for (const {segment} of graphemeSegmenter.segment(clean)) total+=cellWidth(segment);
    return total;
}
export function truncateToWidth(text,width,ellipsis="...",pad=false) {
    if (width<=0) return "";
    if (text.length===0) return pad ? " ".repeat(width) : "";
    const ellipsisWidth=visibleWidth(ellipsis);
    if (ellipsisWidth>=width) {
        const textWidth=visibleWidth(text);
        if (textWidth<=width) return pad ? text+" ".repeat(width-textWidth) : text;
        const clipped=truncateFragmentToWidth(ellipsis,width);
        if (clipped.width===0) return pad ? " ".repeat(width) : "";
        return finalizeTruncatedResult("",0,clipped.text,clipped.width,width,pad);
    }
    if (isPrintableAscii(text)) {
        if (text.length<=width) return pad ? text+" ".repeat(width-text.length) : text;
        const target=width-ellipsisWidth;
        return finalizeTruncatedResult(text.slice(0,target),target,ellipsis,ellipsisWidth,width,pad);
    }
    const target=width-ellipsisWidth;
    let result="", pendingAnsi="", visibleSoFar=0, keptWidth=0;
    let keepContiguous=true, overflowed=false, exhausted=false;
    const hasAnsi=text.includes("\x1b"), hasTabs=text.includes("\t");
    if (!hasAnsi && !hasTabs) {
        for (const {segment} of graphemeSegmenter.segment(text)) {
            const w=cellWidth(segment);
            if (keepContiguous && keptWidth+w<=target) { result+=segment; keptWidth+=w; }
            else keepContiguous=false;
            visibleSoFar+=w;
            if (visibleSoFar>width) { overflowed=true; break; }
        }
        exhausted=!overflowed;
    } else {
        let i=0;
        while (i<text.length) {
            const ansi=extractAnsiCode(text,i);
            if (ansi) { pendingAnsi+=ansi.code; i+=ansi.length; continue; }
            if (text[i]==="\t") {
                if (keepContiguous && keptWidth+3<=target) {
                    if (pendingAnsi) { result+=pendingAnsi; pendingAnsi=""; }
                    result+="\t"; keptWidth+=3;
                } else { keepContiguous=false; pendingAnsi=""; }
                visibleSoFar+=3;
                if (visibleSoFar>width) { overflowed=true; break; }
                i++; continue;
            }
            let end=i;
            while (end<text.length && text[end]!=="\t" && !extractAnsiCode(text,end)) end++;
            for (const {segment} of graphemeSegmenter.segment(text.slice(i,end))) {
                const w=cellWidth(segment);
                if (keepContiguous && keptWidth+w<=target) {
                    if (pendingAnsi) { result+=pendingAnsi; pendingAnsi=""; }
                    result+=segment; keptWidth+=w;
                } else { keepContiguous=false; pendingAnsi=""; }
                visibleSoFar+=w;
                if (visibleSoFar>width) { overflowed=true; break; }
            }
            if (overflowed) break;
            i=end;
        }
        exhausted=i>=text.length;
    }
    if (!overflowed && exhausted) {
        return pad ? text+" ".repeat(Math.max(0,width-visibleSoFar)) : text;
    }
    return finalizeTruncatedResult(result,keptWidth,ellipsis,ellipsisWidth,width,pad);
}
const selectKeys = {
    "tui.select.up": ["up"],
    "tui.select.down": ["down"],
    "tui.select.confirm": ["enter"],
    "tui.select.cancel": ["escape", "ctrl+c"],
};

export class SelectList {
    constructor(items, maxVisible, theme, layout = {}) {
        this.items = items;
        this.filteredItems = items;
        this.maxVisible = maxVisible;
        this.theme = theme;
        this.layout = layout;
        this.selectedIndex = 0;
    }
    setFilter(filter) {
        const prefix = filter.toLowerCase();
        this.filteredItems = this.items.filter(item => item.value.toLowerCase().startsWith(prefix));
        this.selectedIndex = 0;
        this.pressedIndex = undefined;
    }
    setSelectedIndex(index) {
        this.selectedIndex = Math.max(0, Math.min(index, this.filteredItems.length - 1));
    }
    getSelectedItem() { return this.filteredItems[this.selectedIndex] ?? null; }
    invalidate() {}

    handleInput(data) {
        const configured = globalThis[Symbol.for("pi-port.select-keybindings")];
        const matches = action => configured
            ? configured.matches(data, action)
            : selectKeys[action].some(key => matchesKey(data, key));
        const length = this.filteredItems.length;
        if (matches("tui.select.up")) {
            if (length) this.moveSelection((this.selectedIndex + length - 1) % length, true);
        } else if (matches("tui.select.down")) {
            if (length) this.moveSelection((this.selectedIndex + 1) % length, true);
        } else if (matches("tui.select.confirm")) {
            const item = this.getSelectedItem();
            if (item) this.onSelect?.(item);
        } else if (matches("tui.select.cancel")) {
            this.onCancel?.();
        }
    }
    moveSelection(index, notifyUnchanged = false) {
        const previous = this.selectedIndex;
        this.setSelectedIndex(index);
        const item = this.getSelectedItem();
        if (item && (notifyUnchanged || previous !== this.selectedIndex)) this.onSelectionChange?.(item);
        return previous !== this.selectedIndex;
    }
    visibleRange() {
        const length = this.filteredItems.length;
        const start = Math.max(0, Math.min(
            this.selectedIndex - Math.floor(this.maxVisible / 2), length - this.maxVisible,
        ));
        return [start, Math.min(start + this.maxVisible, length)];
    }
    handleMouse(event) {
        if (!this.filteredItems.length) return;
        if (event.type === "wheel" && event.wheelDelta) {
            const render = this.moveSelection(this.selectedIndex + Math.sign(event.wheelDelta));
            return {handled: true, render};
        }
        if (event.button !== "left" || !["press", "click"].includes(event.type)) return;
        const [start, end] = this.visibleRange();
        const index = start + event.y;
        if (index < start || index >= end) return;
        if (event.type === "press") {
            this.pressedIndex = index;
            this.moveSelection(index);
            return {handled: true, focus: true};
        }
        this.moveSelection(this.pressedIndex ?? index);
        this.pressedIndex = undefined;
        const item = this.getSelectedItem();
        if (item) this.onSelect?.(item);
        return {handled: true};
    }

    render(width) {
        const length = this.filteredItems.length;
        if (!length) return [this.theme.noMatch(truncateToWidth("  No matching commands", width, ""))];
        const min = this.layout.minPrimaryColumnWidth ?? this.layout.maxPrimaryColumnWidth ?? 32;
        const max = this.layout.maxPrimaryColumnWidth ?? this.layout.minPrimaryColumnWidth ?? 32;
        const widest = this.filteredItems.reduce((columns, item) =>
            Math.max(columns, visibleWidth(item.label || item.value) + 2), 0);
        const primary = Math.max(1, Math.min(Math.max(min, max), Math.max(Math.min(min, max), widest)));
        const [start, end] = this.visibleRange();
        const rows = [];
        for (let index = start; index < end; index++) {
            const item = this.filteredItems[index];
            const selected = index === this.selectedIndex;
            const prefix = selected ? "→ " : "  ";
            const description = item.description?.replace(/[\r\n]+/g, " ").trim();
            const column = Math.max(1, Math.min(primary, width - 6));
            const styled = text => selected ? this.theme.selectedText(text) : text;
            if (description && width > 40 && width - column - 4 > 10) {
                const label = this.primaryText(item, selected, Math.max(1, column - 2), column);
                const spacing = " ".repeat(Math.max(1, column - visibleWidth(label)));
                const detail = spacing + truncateToWidth(description, width - column - 4, "");
                rows.push(styled(prefix + label + (selected ? detail : this.theme.description(detail))));
            } else {
                const available = Math.max(0, width - 4);
                const line = prefix + this.primaryText(item, selected, available, available);
                rows.push(styled(truncateToWidth(line, width, "")));
            }
        }
        if (start > 0 || end < length) {
            const info = truncateToWidth(`  (${this.selectedIndex + 1}/${length})`, Math.max(0, width - 2), "");
            rows.push(this.theme.scrollInfo(info));
        }
        return rows;
    }
    primaryText(item, isSelected, maxWidth, columnWidth) {
        const text = item.label || item.value;
        const displayed = this.layout.truncatePrimary?.({text, maxWidth, columnWidth, item, isSelected}) ?? text;
        return truncateToWidth(displayed, maxWidth, "");
    }
}

// Default input actions are executed by the native editor so its keybindings,
// undo stack, paste handling and completion menu also work for subclasses.
export const CURSOR_MARKER="\x1b_pi:c\x07";
export class Editor {
    constructor(tui,theme) {
        this.tui=tui;
        this.theme=theme;
        this.borderColor=theme.borderColor;
        this.text="";
        this.focused=false;
        this.paddingX=0;
    }
    getText(){return this.text;}
    getExpandedText(){return this.text;}
    setText(text){this.text=text;this.tui.requestRender();}
    insertTextAtCursor(text){this.setText(this.text+text);this.onChange?.(this.text);}
    handleInput(){this[Symbol.for("pi-port.native-editor-input")]=true;}
    invalidate(){}
    setPaddingX(padding){this.paddingX=padding;}
    getPaddingX(){return this.paddingX;}
    setAutocompleteProvider(provider){this.autocompleteProvider=provider;}
    setAutocompleteMaxVisible(value){this.autocompleteMaxVisible=value;}
    getAutocompleteMaxVisible(){return this.autocompleteMaxVisible;}
    render(width){
        const pad=" ".repeat(this.paddingX);
        return this.text.split("\n").map((line,i)=>truncateToWidth(pad+(i?"  ":"> ")+line,width,""));
    }
}
export class CustomEditor extends Editor {
    constructor(tui,theme,keybindings){super(tui,theme);this.keybindings=keybindings;this.actionHandlers=new Map();}
    onAction(action,handler){this.actionHandlers.set(action,handler);}
}

// Pi v1.0.0 packages/tui/src/fuzzy.ts. Lower scores are better matches.
export function fuzzyMatch(query, text) {
    const queryLower = query.toLowerCase();
    const textLower = text.toLowerCase();
    const matchQuery = (normalizedQuery) => {
        if (normalizedQuery.length === 0) return {matches: true, score: 0};
        if (normalizedQuery.length > textLower.length) return {matches: false, score: 0};
        let queryIndex = 0;
        let score = 0;
        let lastMatchIndex = -1;
        let consecutiveMatches = 0;
        while (queryIndex < normalizedQuery.length) {
            const index = textLower.indexOf(normalizedQuery[queryIndex], lastMatchIndex + 1);
            if (index === -1) break;
            const wordBoundary = index === 0 || /[\s\-_./:]/.test(textLower[index - 1]);
            if (lastMatchIndex === index - 1) {
                consecutiveMatches++;
                score -= consecutiveMatches * 5;
            } else {
                consecutiveMatches = 0;
                if (lastMatchIndex >= 0) score += (index - lastMatchIndex - 1) * 2;
            }
            if (wordBoundary) score -= 10;
            score += index * 0.1;
            lastMatchIndex = index;
            queryIndex++;
        }
        if (queryIndex < normalizedQuery.length) return {matches: false, score: 0};
        if (normalizedQuery === textLower) score -= 100;
        return {matches: true, score};
    };
    const primaryMatch = matchQuery(queryLower);
    if (primaryMatch.matches) return primaryMatch;
    const alphaNumericMatch = queryLower.match(/^(?<letters>[a-z]+)(?<digits>[0-9]+)$/);
    const numericAlphaMatch = queryLower.match(/^(?<digits>[0-9]+)(?<letters>[a-z]+)$/);
    const swappedQuery = alphaNumericMatch
        ? `${alphaNumericMatch.groups?.digits ?? ""}${alphaNumericMatch.groups?.letters ?? ""}`
        : numericAlphaMatch
            ? `${numericAlphaMatch.groups?.letters ?? ""}${numericAlphaMatch.groups?.digits ?? ""}`
            : "";
    if (!swappedQuery) return primaryMatch;
    const swappedMatch = matchQuery(swappedQuery);
    return swappedMatch.matches ? {matches: true, score: swappedMatch.score + 5} : primaryMatch;
}
export function fuzzyFilter(items, query, getText) {
    if (!query.trim()) return items;
    const tokens = query.trim().split(/[\s/]+/).filter((token) => token.length > 0);
    if (!tokens.length) return items;
    const results = [];
    for (const item of items) {
        const text = String(getText(item) ?? "");
        let totalScore = 0;
        let allMatch = true;
        for (const token of tokens) {
            const match = fuzzyMatch(token, text);
            if (!match.matches) { allMatch = false; break; }
            totalScore += match.score;
        }
        if (allMatch) results.push({item, totalScore});
    }
    results.sort((a, b) => a.totalScore - b.totalScore);
    return results.map((entry) => entry.item);
}

const DEFAULT_LOADER_FRAMES = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
export class Loader extends Text {
    constructor(ui, spinnerColorFn = (text) => text, messageColorFn = (text) => text, message = "Loading...", indicator) {
        super("", 1, 0);
        this.ui = ui;
        this.spinnerColorFn = spinnerColorFn;
        this.messageColorFn = messageColorFn;
        this.message = message;
        this.frames = [...DEFAULT_LOADER_FRAMES];
        this.intervalMs = 80;
        this.currentFrame = 0;
        this.intervalId = null;
        this.renderIndicatorVerbatim = false;
        this.setIndicator(indicator);
    }
    render(width) { return ["", ...super.render(width)]; }
    start() { this.updateDisplay(); this.restartAnimation(); }
    stop() {
        if (this.intervalId) { clearInterval(this.intervalId); this.intervalId = null; }
    }
    setMessage(message) { this.message = message; this.updateDisplay(); }
    invalidate() { super.invalidate(); this.updateDisplay(); }
    setIndicator(indicator) {
        this.renderIndicatorVerbatim = indicator !== undefined;
        this.frames = indicator?.frames !== undefined ? [...indicator.frames] : [...DEFAULT_LOADER_FRAMES];
        this.intervalMs = indicator?.intervalMs && indicator.intervalMs > 0 ? indicator.intervalMs : 80;
        this.currentFrame = 0;
        this.start();
    }
    restartAnimation() {
        this.stop();
        if (this.frames.length <= 1) return;
        this.intervalId = setInterval(() => {
            this.currentFrame = (this.currentFrame + 1) % this.frames.length;
            this.updateDisplay();
        }, this.intervalMs);
    }
    getRenderedIndicator() {
        const frame = this.frames[this.currentFrame] ?? "";
        return this.renderIndicatorVerbatim ? frame : this.spinnerColorFn(frame);
    }
    updateDisplay() {
        const frame = this.getRenderedIndicator();
        const indicator = frame.length > 0 ? `${frame} ` : "";
        this.setText(`${indicator}${this.messageColorFn(this.message)}`);
        this.ui?.requestRender?.();
    }
}
export class CancellableLoader extends Loader {
    constructor(...args) {
        super(...args);
        this.abortController = new AbortController();
    }
    get signal() { return this.abortController.signal; }
    get aborted() { return this.abortController.signal.aborted; }
    handleInput(data) {
        if (matchesKey(data, "escape") || matchesKey(data, "tui.select.cancel")) {
            this.abortController.abort();
            this.onAbort?.();
            return true;
        }
        return false;
    }
    dispose() { this.stop(); }
}

export class Input {
    constructor(options = {}) {
        this.prompt = options.prompt ?? "> ";
        this.placeholder = options.placeholder ?? "";
        this.placeholderStyle = options.placeholderStyle ?? ((text) => text);
        this.value = options.initialValue ?? "";
        this.cursor = this.value.length;
        this.focused = false;
        this.onSubmit = options.onSubmit;
        this.onEscape = options.onEscape;
        this.onChange = options.onChange;
        this.onPaste = options.onPaste;
    }
    getValue() { return this.value; }
    setValue(value) { this.value = value; this.cursor = Math.min(this.cursor, value.length); this.onChange?.(value); }
    setFocused(focused) { this.focused = focused; }
    invalidate() {}
    handleInput(data) {
        if (matchesKey(data, "tui.input.submit") || data === "\r") {
            this.onSubmit?.(this.value);
            return true;
        }
        if (matchesKey(data, "escape") || data === "\x1b") {
            if (this.onEscape) { this.onEscape(); return true; }
        }
        if (data === "\x7f" || data === "\b") {
            if (this.cursor > 0) {
                this.value = this.value.slice(0, this.cursor - 1) + this.value.slice(this.cursor);
                this.cursor--;
                this.onChange?.(this.value);
            }
            return true;
        }
        if (data === "\x1b[D") { this.cursor = Math.max(0, this.cursor - 1); return true; }
        if (data === "\x1b[C") { this.cursor = Math.min(this.value.length, this.cursor + 1); return true; }
        if (data === "\x1b[H" || data === "\x01") { this.cursor = 0; return true; }
        if (data === "\x1b[F" || data === "\x05") { this.cursor = this.value.length; return true; }
        const text = data.replace(/^\x1b\[200~/, "").replace(/\x1b\[201~$/, "").replace(/\x1b\[[0-9;]*[A-Za-z~]/g, "");
        if (text && !text.includes("\x1b")) {
            this.value = this.value.slice(0, this.cursor) + text + this.value.slice(this.cursor);
            this.cursor += text.length;
            this.onChange?.(this.value);
            return true;
        }
        return false;
    }
    render(width) {
        const prompt = this.prompt;
        if (!this.value && this.placeholder && !this.focused) {
            return [truncateToWidth(prompt + this.placeholderStyle(this.placeholder), width, "")];
        }
        const available = Math.max(1, width - visibleWidth(prompt));
        const visible = this.value.length > available ? this.value.slice(-available) : this.value;
        const cursor = Math.max(0, this.cursor - (this.value.length - visible.length));
        const before = visible.slice(0, cursor);
        const after = visible.slice(cursor);
        const marker = this.focused ? `${before}${CURSOR_MARKER}${after}` : visible;
        return [truncateToWidth(prompt + marker, width, "")];
    }
}

export class Markdown {
    constructor(text = "", paddingX = 1, paddingY = 1, theme = {}) {
        this.text = text;
        this.paddingX = paddingX;
        this.paddingY = paddingY;
        this.theme = theme;
    }
    setText(text) { this.text = text; }
    setTheme(theme) { this.theme = theme; }
    invalidate() {}
    render(width) {
        const pad = Math.min(this.paddingX, Math.max(0, Math.floor((width - 1) / 2)));
        const contentWidth = Math.max(1, width - pad * 2);
        const lines = [];
        for (const blank of Array(this.paddingY).fill("")) lines.push(blank);
        let code = false;
        let codeLang = "";
        for (const raw of this.text.split(/\r?\n/)) {
            const fence = raw.match(/^\s*```(.*)$/);
            if (fence) {
                if (code) { code = false; codeLang = ""; }
                else { code = true; codeLang = fence[1].trim(); }
                continue;
            }
            if (code) {
                const styled = this.theme.codeBlock?.(raw) ?? raw;
                for (const line of wrapTextWithAnsi(styled, contentWidth)) lines.push(line);
                continue;
            }
            if (!raw.trim()) { lines.push(""); continue; }
            const heading = raw.match(/^(#{1,6})\s+(.*)$/);
            if (heading) {
                const style = this.theme.heading ?? ((text) => text);
                const styled = style(heading[2]);
                for (const line of wrapTextWithAnsi(styled, contentWidth)) lines.push(line);
                continue;
            }
            if (/^\s*([-*_])\1{2,}\s*$/.test(raw)) {
                const rule = this.theme.hr?.("─".repeat(contentWidth)) ?? "─".repeat(contentWidth);
                lines.push(rule);
                continue;
            }
            const quote = raw.match(/^>\s?(.*)$/);
            if (quote) {
                const border = this.theme.quoteBorder?.("│ ") ?? "│ ";
                const body = this.theme.quote?.(quote[1]) ?? quote[1];
                for (const line of wrapTextWithAnsi(body, Math.max(1, contentWidth - 2))) lines.push(border + line);
                continue;
            }
            const list = raw.match(/^(\s*)([-*+]|\d+[.)])\s+(.*)$/);
            if (list) {
                const bullet = this.theme.listBullet?.(list[2] + " ") ?? (list[2] + " ");
                const indent = " ".repeat(list[1].length);
                const wrapped = wrapTextWithAnsi(list[3], Math.max(1, contentWidth - visibleWidth(bullet)));
                wrapped.forEach((line, index) => lines.push(indent + (index ? " ".repeat(visibleWidth(bullet)) : bullet) + line));
                continue;
            }
            let styled = raw;
            styled = styled.replace(/\*\*([^*]+)\*\*/g, (_, text) => this.theme.bold?.(text) ?? text);
            styled = styled.replace(/(^|[^*])\*([^*]+)\*/g, (_, prefix, text) => prefix + (this.theme.italic?.(text) ?? text));
            styled = styled.replace(/`([^`]+)`/g, (_, text) => this.theme.code?.(text) ?? text);
            styled = styled.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, text, url) =>
                (this.theme.link?.(text) ?? text) + " (" + (this.theme.linkUrl?.(url) ?? url) + ")");
            for (const line of wrapTextWithAnsi(styled, contentWidth)) lines.push(line);
        }
        for (const blank of Array(this.paddingY).fill("")) lines.push(blank);
        const left = " ".repeat(pad);
        return lines.map((line) => truncateToWidth(left + line + " ".repeat(Math.max(0, width - pad - visibleWidth(line))), width, ""));
    }
}

export class SettingsList {
    constructor(items, maxVisible, theme, onChange, onCancel, options = {}) {
        this.items = items;
        this.filteredItems = items;
        this.theme = theme;
        this.selectedIndex = 0;
        this.maxVisible = Math.max(1, maxVisible);
        this.onChange = onChange;
        this.onCancel = onCancel;
        this.searchEnabled = options.enableSearch ?? false;
        this.searchInput = this.searchEnabled ? new Input() : undefined;
        this.submenuComponent = null;
        this.submenuItemIndex = null;
        this.navigateAfterClose = null;
    }
    updateValue(id, newValue) {
        const item = this.items.find((entry) => entry.id === id);
        if (item) item.currentValue = newValue;
    }
    selectItem(id) {
        const displayItems = this.getDisplayItems();
        const index = displayItems.findIndex((entry) => entry.id === id);
        if (index !== -1) this.selectedIndex = index;
    }
    invalidate() { this.submenuComponent?.invalidate?.(); }
    getDisplayItems() { return this.searchEnabled ? this.filteredItems : this.items; }
    getVisibleRange(displayItems) {
        const startIndex = Math.max(0, Math.min(this.selectedIndex - Math.floor(this.maxVisible / 2), displayItems.length - this.maxVisible));
        return {startIndex, endIndex: Math.min(startIndex + this.maxVisible, displayItems.length)};
    }
    activateItem() {
        const item = this.getDisplayItems()[this.selectedIndex];
        if (!item) return;
        if (item.submenu) {
            this.submenuItemIndex = this.selectedIndex;
            const open = (selectedValue, options) => {
                if (selectedValue !== undefined) {
                    item.currentValue = selectedValue;
                    this.onChange?.(item.id, selectedValue);
                }
                if (options?.navigateTo) this.navigateAfterClose = options.navigateTo;
                this.closeSubmenu();
            };
            this.submenuComponent = typeof item.submenu === "function" ? item.submenu(item.currentValue, open) : item.submenu;
        } else if (item.values?.length) {
            const currentIndex = item.values.indexOf(item.currentValue);
            const newValue = item.values[(currentIndex + 1) % item.values.length];
            item.currentValue = newValue;
            this.onChange?.(item.id, newValue);
        }
    }
    closeSubmenu() {
        this.submenuComponent = null;
        if (this.navigateAfterClose !== null) {
            const id = this.navigateAfterClose;
            this.navigateAfterClose = null;
            this.submenuItemIndex = null;
            this.selectItem(id);
            this.activateItem();
        } else if (this.submenuItemIndex !== null) {
            this.selectedIndex = this.submenuItemIndex;
            this.submenuItemIndex = null;
        }
    }
    applyFilter(query) {
        this.filteredItems = fuzzyFilter(this.items, query, (item) => item.label);
        this.selectedIndex = 0;
    }
    addHintLine(lines, width) {
        lines.push("");
        const hint = this.searchEnabled
            ? "  Type to search · Enter/Space to change · Esc to cancel"
            : "  Enter/Space to change · Esc to cancel";
        lines.push(truncateToWidth(this.theme.hint?.(hint) ?? hint, width, ""));
    }
    handleInput(data) {
        if (this.submenuComponent) {
            this.submenuComponent.handleInput?.(data);
            return;
        }
        const displayItems = this.getDisplayItems();
        if (matchesKey(data, "tui.select.up")) {
            if (displayItems.length) this.selectedIndex = this.selectedIndex === 0 ? displayItems.length - 1 : this.selectedIndex - 1;
        } else if (matchesKey(data, "tui.select.down")) {
            if (displayItems.length) this.selectedIndex = this.selectedIndex === displayItems.length - 1 ? 0 : this.selectedIndex + 1;
        } else if (matchesKey(data, "tui.select.confirm") || (data === " " && (!this.searchEnabled || !this.searchInput?.getValue()))) {
            this.activateItem();
        } else if (matchesKey(data, "tui.select.cancel")) {
            this.onCancel?.();
        } else if (this.searchEnabled && this.searchInput) {
            this.searchInput.handleInput(data);
            this.applyFilter(this.searchInput.getValue());
        }
    }
    render(width) {
        if (this.submenuComponent) return this.submenuComponent.render(width);
        const lines = [];
        if (this.searchEnabled && this.searchInput) {
            lines.push(...this.searchInput.render(width));
            lines.push("");
        }
        if (this.items.length === 0) {
            const hint = this.theme.hint?.("  No settings available") ?? "  No settings available";
            lines.push(hint);
            this.addHintLine(lines, width);
            return lines;
        }
        const displayItems = this.getDisplayItems();
        if (displayItems.length === 0) {
            const hint = this.theme.hint?.("  No matching settings") ?? "  No matching settings";
            lines.push(truncateToWidth(hint, width, ""));
            this.addHintLine(lines, width);
            return lines;
        }
        const {startIndex, endIndex} = this.getVisibleRange(displayItems);
        const maxLabelWidth = Math.min(36, Math.max(...this.items.map((item) => visibleWidth(item.label))));
        for (let index = startIndex; index < endIndex; index++) {
            const item = displayItems[index];
            const selected = index === this.selectedIndex;
            const prefix = selected ? (this.theme.cursor ?? "→ ") : "  ";
            const label = item.label + " ".repeat(Math.max(0, maxLabelWidth - visibleWidth(item.label)));
            const labelText = this.theme.label?.(label, selected) ?? label;
            const separator = "  ";
            const valueMaxWidth = width - visibleWidth(prefix) - maxLabelWidth - visibleWidth(separator) - 2;
            const valueText = this.theme.value?.(truncateToWidth(String(item.currentValue ?? ""), valueMaxWidth, ""), selected)
                ?? String(item.currentValue ?? "");
            lines.push(truncateToWidth(prefix + labelText + separator + valueText, width, ""));
        }
        if (startIndex > 0 || endIndex < displayItems.length) {
            const scrollText = `  (${this.selectedIndex + 1}/${displayItems.length})`;
            lines.push(this.theme.hint?.(truncateToWidth(scrollText, width - 2, "")) ?? scrollText);
        }
        const selectedItem = displayItems[this.selectedIndex];
        if (selectedItem?.description) {
            lines.push("");
            for (const line of wrapTextWithAnsi(selectedItem.description, width - 4)) {
                lines.push(this.theme.description?.(`  ${line}`) ?? `  ${line}`);
            }
        }
        this.addHintLine(lines, width);
        return lines;
    }
}

export class DynamicBorder {
    constructor(color = (text) => text) { this.color = color; }
    invalidate() {}
    render(width) { return [this.color("─".repeat(Math.max(0, width)))]; }
}

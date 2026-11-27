import {stripVTControlCharacters} from "node:util";

// Basic text components for extensions without a local pi-tui installation.
// The terminal wraps the resulting Unicode text to its actual column width.
export class Text {
    constructor(text = "", paddingX = 1, paddingY = 1) {
        this.text = text;
        this.paddingX = paddingX;
        this.paddingY = paddingY;
    }
    setText(text) { this.text = text; }
    setCustomBgFn(fn) { this.bg = fn; }
    invalidate() {}
    render(width) {
        const pad = " ".repeat(Math.min(this.paddingX, Math.floor(width / 2)));
        const blank = Array(this.paddingY).fill("");
        return [...blank, ...this.text.split("\n").map(line => {
            const row = pad + line + pad;
            return this.bg ? this.bg(row) : row;
        }), ...blank];
    }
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

const segments = new Intl.Segmenter(undefined, {granularity:"grapheme"});
function cellWidth(cluster) {
    if (/^[\p{Mark}\p{Control}\p{Format}]+$/u.test(cluster)) return 0;
    if (/\p{Extended_Pictographic}|\p{Regional_Indicator}/u.test(cluster)) return 2;
    const code=cluster.codePointAt(0);
    return code>=0x1100 && (code<=0x115f || (code>=0x2e80 && code<=0xa4cf)
        || (code>=0xac00 && code<=0xd7a3) || (code>=0xf900 && code<=0xfaff)
        || (code>=0xfe10 && code<=0xfe6f) || (code>=0xff01 && code<=0xff60)
        || (code>=0x20000 && code<=0x3fffd)) ? 2 : 1;
}
export function visibleWidth(text) {
    let total=0;
    for (const {segment} of segments.segment(stripVTControlCharacters(text))) total+=cellWidth(segment);
    return total;
}
export function truncateToWidth(text,width,ellipsis="…",pad=false) {
    const total=visibleWidth(text);
    if (total<=width) return text+(pad?" ".repeat(width-total):"");
    let result="", used=0;
    const end=visibleWidth(ellipsis)<=width ? ellipsis : "";
    const budget=Math.max(0,width-visibleWidth(end));
    const sgr=/\x1b\[[0-9;:]*m/;
    let done=false;
    for (const piece of text.split(/(\x1b\[[0-9;:]*m)/)) {
        if (sgr.test(piece)) { result+=piece; continue; }
        for (const {segment} of segments.segment(piece)) {
            const cells=cellWidth(segment);
            if (used+cells>budget) {done=true; break;}
            used+=cells;
            result+=segment;
        }
        if (done) break;
    }
    if(sgr.test(result)) result+="\x1b[0m";
    return result+end+(pad?" ".repeat(budget-used):"");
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

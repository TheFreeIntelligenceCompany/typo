// The embedded extension module also contains the pinned Pi text and key utilities.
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

const selectKeys = {
    "tui.select.up": ["up"],
    "tui.select.down": ["down"],
    "tui.select.confirm": ["enter"],
    "tui.select.cancel": ["escape", "ctrl+c"],
};

function matchesSelectAction(data, action) {
    const configured = globalThis[Symbol.for("pi-port.select-keybindings")];
    return configured ? configured.matches(data, action) : selectKeys[action].some(key => matchesKey(data, key));
}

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
        const length = this.filteredItems.length;
        if (matchesSelectAction(data, "tui.select.up")) {
            if (length) this.moveSelection((this.selectedIndex + length - 1) % length, true);
        } else if (matchesSelectAction(data, "tui.select.down")) {
            if (length) this.moveSelection((this.selectedIndex + 1) % length, true);
        } else if (matchesSelectAction(data, "tui.select.confirm")) {
            const item = this.getSelectedItem();
            if (item) this.onSelect?.(item);
        } else if (matchesSelectAction(data, "tui.select.cancel")) {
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
        if (matchesSelectAction(data, "tui.select.up")) {
            if (displayItems.length) this.selectedIndex = this.selectedIndex === 0 ? displayItems.length - 1 : this.selectedIndex - 1;
        } else if (matchesSelectAction(data, "tui.select.down")) {
            if (displayItems.length) this.selectedIndex = this.selectedIndex === displayItems.length - 1 ? 0 : this.selectedIndex + 1;
        } else if (matchesSelectAction(data, "tui.select.confirm") || (data === " " && (!this.searchEnabled || !this.searchInput?.getValue()))) {
            this.activateItem();
        } else if (matchesSelectAction(data, "tui.select.cancel")) {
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

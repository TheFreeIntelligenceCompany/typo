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

// The public Editor is vendored from Pi 1.0.0 in vendor/pi-tui/editor.mjs,
// which is concatenated before this module.  CustomEditor keeps the native
// Rust editor as the owner of ordinary editing keys for subclasses, while a
// plain `new Editor(...)` runs the pinned JavaScript component.
export const CURSOR_MARKER="\x1b_pi:c\x07";
export class CustomEditor extends Editor {
    constructor(tui,theme,keybindings,options){
        super(tui,theme,options);
        this.keybindings=keybindings;
        this.actionHandlers=new Map();
    }
    handleInput(){this[Symbol.for("pi-port.native-editor-input")]=true;}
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

// The Input component below is the pinned packages/tui/src/components/input.ts.
// Width and column helpers come from vendor/pi-tui/text.mjs; key decoding comes
// from vendor/pi-tui/keys.mjs.  KillRing, UndoStack and word navigation are
// ported here so the extension bundle does not need another module.
// text.mjs already declares the shared grapheme/word segmenters.
const PUNCTUATION_REGEX = /[(){}[\]<>.,;:'"!?+\-=*/\\|&%^$#@~`]/;
const isWhitespaceChar = char => /\s/.test(char);

// Ported from packages/tui/src/word-navigation.ts.  The optional segment and
// atomic-segment hooks let the editor treat paste markers as one unit.
function findWordBackward(text, cursor, options) {
    if (cursor <= 0) return 0;
    const textBeforeCursor = text.slice(0, cursor);
    const segmentFn = options?.segment;
    const isAtomic = options?.isAtomicSegment;
    const segments = segmentFn ? [...segmentFn(textBeforeCursor)] : [...wordSegmenter.segment(textBeforeCursor)];
    let newCursor = cursor;
    while (segments.length > 0
        && !isAtomic?.(segments[segments.length - 1]?.segment || "")
        && isWhitespaceChar(segments[segments.length - 1]?.segment || "")) {
        newCursor -= segments.pop()?.segment.length || 0;
    }
    if (segments.length === 0) return newCursor;
    const last = segments[segments.length - 1];
    if (isAtomic?.(last.segment)) {
        newCursor -= last.segment.length;
    } else if (last.isWordLike) {
        const segment = last.segment;
        const matches = [...segment.matchAll(new RegExp(PUNCTUATION_REGEX, "g"))];
        if (matches.length <= 0) newCursor -= segment.length;
        else {
            const lastMatch = matches[matches.length - 1];
            newCursor -= segment.length - (lastMatch.index + lastMatch[0].length);
        }
    } else {
        while (segments.length > 0
            && !isAtomic?.(segments[segments.length - 1]?.segment || "")
            && !segments[segments.length - 1]?.isWordLike
            && !isWhitespaceChar(segments[segments.length - 1]?.segment || "")) {
            newCursor -= segments.pop()?.segment.length || 0;
        }
    }
    return newCursor;
}

function findWordForward(text, cursor, options) {
    if (cursor >= text.length) return text.length;
    const textAfterCursor = text.slice(cursor);
    const segmentFn = options?.segment;
    const isAtomic = options?.isAtomicSegment;
    const segments = segmentFn ? segmentFn(textAfterCursor) : wordSegmenter.segment(textAfterCursor);
    const iterator = segments[Symbol.iterator]();
    let next = iterator.next();
    let newCursor = cursor;
    while (!next.done && !isAtomic?.(next.value.segment) && isWhitespaceChar(next.value.segment)) {
        newCursor += next.value.segment.length;
        next = iterator.next();
    }
    if (next.done) return newCursor;
    if (isAtomic?.(next.value.segment)) {
        newCursor += next.value.segment.length;
    } else if (next.value.isWordLike) {
        newCursor += PUNCTUATION_REGEX.exec(next.value.segment)?.index ?? next.value.segment.length;
    } else {
        while (!next.done
            && !isAtomic?.(next.value.segment)
            && !next.value.isWordLike
            && !isWhitespaceChar(next.value.segment)) {
            newCursor += next.value.segment.length;
            next = iterator.next();
        }
    }
    return newCursor;
}

class KillRing {
    constructor() { this.ring = []; }
    push(text, opts) {
        if (!text) return;
        if (opts.accumulate && this.ring.length > 0) {
            const last = this.ring.pop();
            this.ring.push(opts.prepend ? text + last : last + text);
        } else this.ring.push(text);
    }
    peek() { return this.ring.length > 0 ? this.ring[this.ring.length - 1] : undefined; }
    rotate() {
        if (this.ring.length > 1) {
            const last = this.ring.pop();
            this.ring.unshift(last);
        }
    }
    get length() { return this.ring.length; }
}

class UndoStack {
    constructor() { this.stack = []; }
    push(state) { this.stack.push(structuredClone(state)); }
    pop() { return this.stack.pop(); }
    clear() { this.stack.length = 0; }
    get length() { return this.stack.length; }
}

// The host installs one shared keybinding manager for every component.
const fallbackKeys = {
    "tui.select.cancel": ["escape", "ctrl+c"],
    "tui.editor.undo": "ctrl+-",
    "tui.input.submit": "enter",
    "tui.editor.deleteCharBackward": "backspace",
    "tui.editor.deleteCharForward": ["delete", "ctrl+d"],
    "tui.editor.deleteWordBackward": ["ctrl+w", "alt+backspace"],
    "tui.editor.deleteWordForward": ["alt+d", "alt+delete"],
    "tui.editor.deleteToLineStart": "ctrl+u",
    "tui.editor.deleteToLineEnd": "ctrl+k",
    "tui.editor.yank": "ctrl+y",
    "tui.editor.yankPop": "alt+y",
    "tui.editor.cursorLeft": ["left", "ctrl+b"],
    "tui.editor.cursorRight": ["right", "ctrl+f"],
    "tui.editor.cursorLineStart": ["home", "ctrl+home", "ctrl+a"],
    "tui.editor.cursorLineEnd": ["end", "ctrl+end", "ctrl+e"],
    "tui.editor.cursorWordLeft": ["alt+left", "ctrl+left", "alt+b"],
    "tui.editor.cursorWordRight": ["alt+right", "ctrl+right", "alt+f"],
};
const fallbackKeybindings = {
    user: {},
    getKeys(action) {
        const value = this.user[action] ?? fallbackKeys[action] ?? [];
        return Array.isArray(value) ? [...value] : [value];
    },
    setUserBindings(value) { this.user = {...value}; },
    getUserBindings() { return {...this.user}; },
    getResolvedBindings() { return {...fallbackKeys, ...this.user}; },
    getConflicts() { return []; },
    matches(data, action) { return this.getKeys(action).some(key => matchesKey(data, key)); },
};
export function getKeybindings() {
    return globalThis[Symbol.for("pi-port.select-keybindings")] ?? fallbackKeybindings;
}
export function setKeybindings(manager) {
    globalThis[Symbol.for("pi-port.select-keybindings")] = manager;
}

export class Input {
    constructor(options = {}) {
        this.prompt = options.prompt ?? "> ";
        this.placeholder = options.placeholder ?? "";
        this.placeholderStyle = options.placeholderStyle ?? (text => text);
        this.value = options.initialValue ?? "";
        this.cursor = this.value.length;
        this.renderedStartColumn = 0;
        this.onSubmit = options.onSubmit;
        this.onEscape = options.onEscape;
        this.focused = false;
        this.pasteBuffer = "";
        this.isInPaste = false;
        this.killRing = new KillRing();
        this.lastAction = null;
        this.undoStack = new UndoStack();
    }
    getValue() { return this.value; }
    setValue(value) { this.value = value; this.cursor = Math.min(this.cursor, value.length); }
    setFocused(focused) { this.focused = focused; }
    invalidate() {}

    handleInput(data) {
        if (data.includes("\x1b[200~")) {
            this.isInPaste = true;
            this.pasteBuffer = "";
            data = data.replace("\x1b[200~", "");
        }
        if (this.isInPaste) {
            this.pasteBuffer += data;
            const endIndex = this.pasteBuffer.indexOf("\x1b[201~");
            if (endIndex !== -1) {
                const pasteContent = this.pasteBuffer.substring(0, endIndex);
                this.handlePaste(pasteContent);
                this.isInPaste = false;
                const remaining = this.pasteBuffer.substring(endIndex + 6);
                this.pasteBuffer = "";
                if (remaining) this.handleInput(remaining);
            }
            return;
        }

        const kb = getKeybindings();
        if (kb.matches(data, "tui.select.cancel")) {
            if (this.onEscape) this.onEscape();
            return;
        }
        if (kb.matches(data, "tui.editor.undo")) { this.undo(); return; }
        if (kb.matches(data, "tui.input.submit") || data === "\n") {
            if (this.onSubmit) this.onSubmit(this.value);
            return;
        }
        if (kb.matches(data, "tui.editor.deleteCharBackward")) { this.handleBackspace(); return; }
        if (kb.matches(data, "tui.editor.deleteCharForward")) { this.handleForwardDelete(); return; }
        if (kb.matches(data, "tui.editor.deleteWordBackward")) { this.deleteWordBackwards(); return; }
        if (kb.matches(data, "tui.editor.deleteWordForward")) { this.deleteWordForward(); return; }
        if (kb.matches(data, "tui.editor.deleteToLineStart")) { this.deleteToLineStart(); return; }
        if (kb.matches(data, "tui.editor.deleteToLineEnd")) { this.deleteToLineEnd(); return; }
        if (kb.matches(data, "tui.editor.yank")) { this.yank(); return; }
        if (kb.matches(data, "tui.editor.yankPop")) { this.yankPop(); return; }
        if (kb.matches(data, "tui.editor.cursorLeft")) {
            this.lastAction = null;
            if (this.cursor > 0) {
                const graphemes = [...graphemeSegmenter.segment(this.value.slice(0, this.cursor))];
                const lastGrapheme = graphemes[graphemes.length - 1];
                this.cursor -= lastGrapheme ? lastGrapheme.segment.length : 1;
            }
            return;
        }
        if (kb.matches(data, "tui.editor.cursorRight")) {
            this.lastAction = null;
            if (this.cursor < this.value.length) {
                const graphemes = [...graphemeSegmenter.segment(this.value.slice(this.cursor))];
                const firstGrapheme = graphemes[0];
                this.cursor += firstGrapheme ? firstGrapheme.segment.length : 1;
            }
            return;
        }
        if (kb.matches(data, "tui.editor.cursorLineStart")) { this.lastAction = null; this.cursor = 0; return; }
        if (kb.matches(data, "tui.editor.cursorLineEnd")) { this.lastAction = null; this.cursor = this.value.length; return; }
        if (kb.matches(data, "tui.editor.cursorWordLeft")) { this.moveWordBackwards(); return; }
        if (kb.matches(data, "tui.editor.cursorWordRight")) { this.moveWordForwards(); return; }

        // Kitty CSI-u printable character (e.g. \x1b[97u for 'a').
        const kittyPrintable = decodeKittyPrintable(data);
        if (kittyPrintable !== undefined) { this.insertCharacter(kittyPrintable); return; }

        const hasControlChars = [...data].some(ch => {
            const code = ch.charCodeAt(0);
            return code < 32 || code === 0x7f || (code >= 0x80 && code <= 0x9f);
        });
        if (!hasControlChars) this.insertCharacter(data);
    }

    handleMouse(event) {
        if (event.type !== "press" || event.button !== "left" || event.y !== 0) return undefined;
        const visibleColumn = Math.max(0, event.x - 2);
        const targetColumn = this.renderedStartColumn + visibleColumn;
        let currentColumn = 0;
        this.cursor = this.value.length;
        for (const grapheme of graphemeSegmenter.segment(this.value)) {
            const nextColumn = currentColumn + visibleWidth(grapheme.segment);
            if (targetColumn < nextColumn) { this.cursor = grapheme.index; break; }
            currentColumn = nextColumn;
        }
        this.lastAction = null;
        return {handled: true, focus: true};
    }

    insertCharacter(char) {
        if (isWhitespaceChar(char) || this.lastAction !== "type-word") this.pushUndo();
        this.lastAction = "type-word";
        this.value = this.value.slice(0, this.cursor) + char + this.value.slice(this.cursor);
        this.cursor += char.length;
    }

    handleBackspace() {
        this.lastAction = null;
        if (this.cursor > 0) {
            this.pushUndo();
            const graphemes = [...graphemeSegmenter.segment(this.value.slice(0, this.cursor))];
            const lastGrapheme = graphemes[graphemes.length - 1];
            const length = lastGrapheme ? lastGrapheme.segment.length : 1;
            this.value = this.value.slice(0, this.cursor - length) + this.value.slice(this.cursor);
            this.cursor -= length;
        }
    }

    handleForwardDelete() {
        this.lastAction = null;
        if (this.cursor < this.value.length) {
            this.pushUndo();
            const graphemes = [...graphemeSegmenter.segment(this.value.slice(this.cursor))];
            const firstGrapheme = graphemes[0];
            const length = firstGrapheme ? firstGrapheme.segment.length : 1;
            this.value = this.value.slice(0, this.cursor) + this.value.slice(this.cursor + length);
        }
    }

    deleteToLineStart() {
        if (this.cursor === 0) return;
        this.pushUndo();
        const deletedText = this.value.slice(0, this.cursor);
        this.killRing.push(deletedText, {prepend: true, accumulate: this.lastAction === "kill"});
        this.lastAction = "kill";
        this.value = this.value.slice(this.cursor);
        this.cursor = 0;
    }

    deleteToLineEnd() {
        if (this.cursor >= this.value.length) return;
        this.pushUndo();
        const deletedText = this.value.slice(this.cursor);
        this.killRing.push(deletedText, {prepend: false, accumulate: this.lastAction === "kill"});
        this.lastAction = "kill";
        this.value = this.value.slice(0, this.cursor);
    }

    deleteWordBackwards() {
        if (this.cursor === 0) return;
        const wasKill = this.lastAction === "kill";
        this.pushUndo();
        const oldCursor = this.cursor;
        this.moveWordBackwards();
        const deleteFrom = this.cursor;
        this.cursor = oldCursor;
        const deletedText = this.value.slice(deleteFrom, this.cursor);
        this.killRing.push(deletedText, {prepend: true, accumulate: wasKill});
        this.lastAction = "kill";
        this.value = this.value.slice(0, deleteFrom) + this.value.slice(this.cursor);
        this.cursor = deleteFrom;
    }

    deleteWordForward() {
        if (this.cursor >= this.value.length) return;
        const wasKill = this.lastAction === "kill";
        this.pushUndo();
        const oldCursor = this.cursor;
        this.moveWordForwards();
        const deleteTo = this.cursor;
        this.cursor = oldCursor;
        const deletedText = this.value.slice(this.cursor, deleteTo);
        this.killRing.push(deletedText, {prepend: false, accumulate: wasKill});
        this.lastAction = "kill";
        this.value = this.value.slice(0, this.cursor) + this.value.slice(deleteTo);
    }

    yank() {
        const text = this.killRing.peek();
        if (!text) return;
        this.pushUndo();
        this.value = this.value.slice(0, this.cursor) + text + this.value.slice(this.cursor);
        this.cursor += text.length;
        this.lastAction = "yank";
    }

    yankPop() {
        if (this.lastAction !== "yank" || this.killRing.length <= 1) return;
        this.pushUndo();
        const prevText = this.killRing.peek() || "";
        this.value = this.value.slice(0, this.cursor - prevText.length) + this.value.slice(this.cursor);
        this.cursor -= prevText.length;
        this.killRing.rotate();
        const text = this.killRing.peek() || "";
        this.value = this.value.slice(0, this.cursor) + text + this.value.slice(this.cursor);
        this.cursor += text.length;
        this.lastAction = "yank";
    }

    pushUndo() { this.undoStack.push({value: this.value, cursor: this.cursor}); }

    undo() {
        const snapshot = this.undoStack.pop();
        if (!snapshot) return;
        this.value = snapshot.value;
        this.cursor = snapshot.cursor;
        this.lastAction = null;
    }

    moveWordBackwards() {
        if (this.cursor === 0) return;
        this.lastAction = null;
        this.cursor = findWordBackward(this.value, this.cursor);
    }

    moveWordForwards() {
        if (this.cursor >= this.value.length) return;
        this.lastAction = null;
        this.cursor = findWordForward(this.value, this.cursor);
    }

    handlePaste(pastedText) {
        this.lastAction = null;
        this.pushUndo();
        const cleanText = pastedText.replace(/\r\n/g, "").replace(/\r/g, "").replace(/\n/g, "").replace(/\t/g, "    ");
        this.value = this.value.slice(0, this.cursor) + cleanText + this.value.slice(this.cursor);
        this.cursor += cleanText.length;
    }

    render(width) {
        const availableWidth = width - visibleWidth(this.prompt);
        if (availableWidth <= 0) return [truncateToWidth(this.prompt, width, "")];

        if (this.value.length === 0 && this.placeholder) {
            const placeholder = truncateToWidth(this.placeholder, availableWidth, "");
            const graphemes = [...graphemeSegmenter.segment(placeholder)];
            const atCursor = graphemes[0]?.segment ?? " ";
            const afterCursor = placeholder.slice(atCursor.length);
            const marker = this.focused ? CURSOR_MARKER : "";
            const cursorChar = `\x1b[7m${this.placeholderStyle(atCursor)}\x1b[27m`;
            const textWithCursor = marker + cursorChar + this.placeholderStyle(afterCursor);
            const padding = " ".repeat(Math.max(0, availableWidth - visibleWidth(textWithCursor)));
            return [this.prompt + textWithCursor + padding];
        }

        let visibleText = "";
        let cursorDisplay = this.cursor;
        this.renderedStartColumn = 0;
        const totalWidth = visibleWidth(this.value);

        if (totalWidth < availableWidth) {
            visibleText = this.value;
        } else {
            const scrollWidth = this.cursor === this.value.length ? availableWidth - 1 : availableWidth;
            const cursorCol = visibleWidth(this.value.slice(0, this.cursor));
            if (scrollWidth > 0) {
                const halfWidth = Math.floor(scrollWidth / 2);
                let startCol = 0;
                if (cursorCol < halfWidth) startCol = 0;
                else if (cursorCol > totalWidth - halfWidth) startCol = Math.max(0, totalWidth - scrollWidth);
                else startCol = Math.max(0, cursorCol - halfWidth);
                this.renderedStartColumn = startCol;
                visibleText = sliceByColumn(this.value, startCol, scrollWidth, true);
                const beforeCursor = sliceByColumn(this.value, startCol, Math.max(0, cursorCol - startCol), true);
                cursorDisplay = beforeCursor.length;
            } else {
                visibleText = "";
                cursorDisplay = 0;
            }
        }

        const graphemes = [...graphemeSegmenter.segment(visibleText.slice(cursorDisplay))];
        const cursorGrapheme = graphemes[0];
        const beforeCursor = visibleText.slice(0, cursorDisplay);
        const atCursor = cursorGrapheme?.segment ?? " ";
        const afterCursor = visibleText.slice(cursorDisplay + atCursor.length);
        const marker = this.focused ? CURSOR_MARKER : "";
        const cursorChar = `\x1b[7m${atCursor}\x1b[27m`;
        const textWithCursor = beforeCursor + marker + cursorChar + afterCursor;
        const visualLength = visibleWidth(textWithCursor);
        const padding = " ".repeat(Math.max(0, availableWidth - visualLength));
        return [this.prompt + textWithCursor + padding];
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

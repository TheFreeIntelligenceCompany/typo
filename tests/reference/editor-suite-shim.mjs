// Instrumentation shim for packages/tui/src/components/editor.ts.
//
// The upstream test file is imported without edits. This subclass records the
// exact Editor API calls and observations so the exporter can replay the same
// command sequence against the production Rust read loop.
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const upstream = process.env.PI_EDITOR_SUITE_UPSTREAM;
if (!upstream) throw new Error("PI_EDITOR_SUITE_UPSTREAM is required");
const real = await import(
	pathToFileURL(join(upstream, "packages/tui/src/components/editor.ts")).href,
);

const record = (event) =>
	globalThis.__editorSuite.record(JSON.parse(JSON.stringify(event)));
// Public editor methods are instrumented on the subclass. Calls they make to
// one another are implementation details, not observations by the test.
let depth = 0;
const observe = (event) => {
	if (depth === 0) record(event);
};
const nested = (fn) => {
	depth += 1;
	try {
		return fn();
	} finally {
		depth -= 1;
	}
};

export const wordWrapLine = (...args) => {
	const result = real.wordWrapLine(...args);
	record({ op: "wordWrapLine", args, result });
	return result;
};

export class Editor extends real.Editor {
	constructor(tui, theme, options = {}) {
		super(tui, theme, options);
		const marker = "__pi_border_color__";
		const painted = theme.borderColor?.(marker) ?? marker;
		const at = painted.indexOf(marker);
		record({
			op: "new",
			width: tui.terminal.columns,
			rows: tui.terminal.rows,
			padding: options.paddingX ?? 0,
			border_color: at < 0 ? null : {
				start: painted.slice(0, at),
				end: painted.slice(at + marker.length),
			},
		});
		// The base class declares onSubmit as a class field, which creates an
		// own data property. Replace it with an accessor so assignments by the
		// tests are observable.
		let callback;
		Object.defineProperty(this, "onSubmit", {
			configurable: true,
			get: () => callback,
			set: (fn) => {
				record({ op: "onSubmit" });
				callback = fn
					? (text) => {
							record({ op: "submitted", text });
							fn(text);
						}
					: undefined;
			},
		});
	}

	handleInput(data) {
		record({ op: "key", data });
		return nested(() => super.handleInput(data));
	}

	setText(text) {
		record({ op: "setText", text });
		return nested(() => super.setText(text));
	}

	addToHistory(text) {
		record({ op: "addToHistory", text });
		return nested(() => super.addToHistory(text));
	}

	insertTextAtCursor(text) {
		record({ op: "insertTextAtCursor", text });
		return nested(() => super.insertTextAtCursor(text));
	}

	setPaddingX(padding) {
		record({ op: "setPaddingX", padding });
		return nested(() => super.setPaddingX(padding));
	}

	setAutocompleteProvider(provider) {
		record({
			op: "setAutocompleteProvider",
			triggers: provider.triggerCharacters ?? [],
		});
		let nextId = 1;
		const wrapped = {
			triggerCharacters: provider.triggerCharacters,
			shouldTriggerFileCompletion: provider.shouldTriggerFileCompletion
				? (lines, line, column) => {
						const result = provider.shouldTriggerFileCompletion(lines, line, column);
						record({ op: "provider_should", lines, line, column, result });
						return result;
					}
				: undefined,
			getSuggestions: async (lines, line, column, options = {}) => {
				const id = nextId++;
				record({
					op: "provider_call",
					id,
					kind: "suggest",
					lines,
					line,
					column,
					force: options.force === true,
				});
				let aborted = false;
				options.signal?.addEventListener(
					"abort",
					() => {
						aborted = true;
						record({ op: "provider_abort", id });
					},
					{ once: true },
				);
				const result = await provider.getSuggestions.call(provider, lines, line, column, options);
				record({ op: "provider_result", id, result: result ?? null, aborted });
				return result;
			},
			applyCompletion: provider.applyCompletion
				? (lines, line, column, item, prefix) => {
						const id = nextId++;
						record({
							op: "provider_call",
							id,
							kind: "apply",
							lines,
							line,
							column,
							item,
							prefix,
						});
						const result = provider.applyCompletion.call(
							provider,
							lines,
							line,
							column,
							item,
							prefix,
						);
						record({
							op: "provider_result",
							id,
							kind: "apply",
							result: result ?? null,
						});
						return result;
					}
				: undefined,
		};
		return nested(() => super.setAutocompleteProvider(wrapped));
	}

	getText() {
		const internal = /runAutocompleteRequest|isAutocompleteRequestCurrent|startAutocompleteRequest/.test(
			new Error().stack ?? "",
		);
		const value = nested(() => super.getText());
		if (!internal) observe({ op: "getText", value });
		return value;
	}

	getCursor() {
		const value = nested(() => super.getCursor());
		observe({ op: "getCursor", value });
		return value;
	}

	getLines() {
		const value = nested(() => super.getLines());
		observe({ op: "getLines", value });
		return value;
	}

	getExpandedText() {
		const value = nested(() => super.getExpandedText());
		observe({ op: "getExpandedText", value });
		return value;
	}

	render(width) {
		const value = nested(() => super.render(width));
		observe({ op: "render", width, value });
		return value;
	}

	isShowingAutocomplete() {
		const value = nested(() => super.isShowingAutocomplete());
		observe({ op: "isShowingAutocomplete", value });
		return value;
	}
}

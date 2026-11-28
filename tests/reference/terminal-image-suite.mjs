// Adapter shim for packages/tui/test/terminal-image.test.ts.
//
// `run-node-suite.mjs --shim` resolves the suite's three imports to generated
// modules whose exports call `state.call(op, args, realImplementation)`. This
// shim supplies those bindings, so the original test bodies and assertions run
// unchanged: on the Pi pass against the pinned TypeScript modules, on the Rust
// pass against the recorded answers of `src/terminal_image.rs`.
//
// Every argument list is normalised to a JSON-safe shape (missing optionals
// become `null`) because the runner compares the two passes structurally, and
// every result is normalised back (`undefined` becomes `null`).

/** Environment keys the suite's `withEnv()` clears and restores. */
const ENV_KEYS = [
	"TERM",
	"TERM_PROGRAM",
	"TERMINAL_EMULATOR",
	"COLORTERM",
	"TMUX",
	"KITTY_WINDOW_ID",
	"GHOSTTY_RESOURCES_DIR",
	"WEZTERM_PANE",
	"ITERM_SESSION_ID",
	"WT_SESSION",
	"CMUX_WORKSPACE_ID",
	"WARP_SESSION_ID",
	"WARP_TERMINAL_SESSION_UUID",
	"PI_HYPERLINKS",
	"PI_IMAGE_PROTOCOL",
	"PI_TRUE_COLOR",
];

const snapshot = () => Object.fromEntries(ENV_KEYS.map(key => [key, process.env[key] ?? null]));

/** Mirrors Pi's `detectCapabilities(probe = probeTmuxHyperlinks)` invocation rule. */
function piWouldInvokeProbe(env, provided) {
	if (!provided) return false;
	if (env.PI_HYPERLINKS === "1" || env.PI_HYPERLINKS === "0") return false;
	const term = (env.TERM ?? "").toLowerCase();
	return Boolean(env.TMUX) || term.startsWith("tmux");
}

const orNull = value => value === undefined ? null : value;
const number = value => value === undefined ? null : value;
const boolean = value => value === undefined ? null : value;

/**
 * Encodes the suite's `{ fallbackColor }` theme as its literal wrapper, so the
 * same value can be rebuilt in Rust (`\x1b[33m{value}\x1b[0m` -> `\x1b[33m`,
 * `\x1b[0m`; identity -> no wrapper).
 */
function themeWrapper(theme) {
	const paint = theme?.fallbackColor ?? (value => value);
	const probe = "\u0000theme-probe\u0000";
	const painted = paint(probe);
	const index = painted.indexOf(probe);
	return index < 0 ? ["", ""] : [painted.slice(0, index), painted.slice(index + probe.length)];
}

function capabilitiesCell(capabilities) {
	return {
		images: capabilities?.images ?? null,
		trueColor: Boolean(capabilities?.trueColor),
		hyperlinks: Boolean(capabilities?.hyperlinks),
	};
}

const overrideCell = (overrides, key) => {
	const value = overrides?.[key];
	return value === undefined ? "absent" : value === null ? "none" : value;
};

function renderResult(result) {
	return result == null ? null : {
		sequence: result.sequence,
		columns: result.columns,
		rows: result.rows,
		imageId: result.imageId ?? null,
	};
}

const TERMINAL_IMAGE = [
	"cropKittyImageLine",
	"deleteAllKittyImages",
	"deleteAllKittyPlacements",
	"deleteKittyImage",
	"detectCapabilities",
	"encodeITerm2",
	"encodeKitty",
	"getCapabilities",
	"getKittyImageMetadata",
	"getKittyImagePlacement",
	"hyperlink",
	"imageFallback",
	"isImageLine",
	"registerKittyImageMetadata",
	"renderImage",
	"resetCapabilitiesCache",
	"setCapabilities",
	"setCapabilityOverrides",
	"setCellDimensions",
];

export const targets = [
	{ specifier: "../src/terminal-image.ts", exports: TERMINAL_IMAGE },
	{ specifier: "../src/components/image.ts", exports: ["Image"] },
	{ specifier: "../src/utils.ts", exports: ["visibleWidth"] },
];

/** Bindings for `../src/terminal-image.ts`. */
function terminalImage(state, real) {
	const call = (op, args, run) =>
		state.phase === "pi" ? state.call(op, args, run, snapshot()) : state.call(op, args, null, snapshot());
	return {
		isImageLine: line => call("isImageLine", [line], () => real.isImageLine(line)),
		detectCapabilities: probe => {
			const env = snapshot();
			const provided = typeof probe === "function";
			const predicted = piWouldInvokeProbe(env, provided);
			// Resolve the probe once so both passes send the same answer and the
			// suite's `probed` flag still observes at most one invocation.
			const returned = predicted ? probe() : false;
			let invoked = false;
			const run = () => {
				const result = real.detectCapabilities(provided ? () => {
					invoked = true;
					return returned;
				} : undefined);
				if (state.phase === "pi" && invoked !== predicted) {
					throw Error(`shim predicted probe=${predicted} but Pi probed ${invoked}`);
				}
				return { caps: capabilitiesCell(result), probeInvoked: invoked };
			};
			// The Rust adapter replays the probe so `probed === false` stays meaningful.
			const value = call("detectCapabilities", [provided, predicted, returned], run);
			return value.caps;
		},
		getCapabilities: () => call("getCapabilities", [], () => capabilitiesCell(real.getCapabilities())),
		setCapabilities: caps => call("setCapabilities", [capabilitiesCell(caps)], () => orNull(real.setCapabilities(caps))),
		setCapabilityOverrides: overrides => call("setCapabilityOverrides", [{
			images: overrideCell(overrides, "images"),
			trueColor: overrideCell(overrides, "trueColor"),
			hyperlinks: overrideCell(overrides, "hyperlinks"),
		}], () => orNull(real.setCapabilityOverrides(overrides))),
		resetCapabilitiesCache: () => call("resetCapabilitiesCache", [], () => orNull(real.resetCapabilitiesCache())),
		setCellDimensions: dimensions => call("setCellDimensions", [{
			widthPx: dimensions.widthPx,
			heightPx: dimensions.heightPx,
		}], () => orNull(real.setCellDimensions(dimensions))),
		encodeKitty: (data, options = {}) => call("encodeKitty", [data, {
			columns: number(options.columns),
			rows: number(options.rows),
			imageId: number(options.imageId),
			moveCursor: boolean(options.moveCursor),
		}], () => real.encodeKitty(data, options)),
		encodeITerm2: (data, options = {}) => call("encodeITerm2", [data, {
			width: options.width ?? null,
			height: options.height ?? null,
			name: options.name ?? null,
			preserveAspectRatio: boolean(options.preserveAspectRatio),
			inline: boolean(options.inline),
		}], () => real.encodeITerm2(data, options)),
		deleteKittyImage: imageId => call("deleteKittyImage", [imageId], () => real.deleteKittyImage(imageId)),
		deleteAllKittyImages: () => call("deleteAllKittyImages", [], () => real.deleteAllKittyImages()),
		deleteAllKittyPlacements: () => call("deleteAllKittyPlacements", [], () => real.deleteAllKittyPlacements()),
		registerKittyImageMetadata: metadata => call("registerKittyImageMetadata", [{
			imageId: metadata.imageId,
			columns: metadata.columns,
			rows: metadata.rows,
			widthPx: metadata.widthPx,
			heightPx: metadata.heightPx,
		}], () => orNull(real.registerKittyImageMetadata(metadata))),
		renderImage: (data, dimensions, options = {}) => call("renderImage", [data, {
			widthPx: dimensions.widthPx,
			heightPx: dimensions.heightPx,
		}, {
			maxWidthCells: number(options.maxWidthCells),
			maxHeightCells: number(options.maxHeightCells),
			preserveAspectRatio: boolean(options.preserveAspectRatio),
			moveCursor: boolean(options.moveCursor),
			imageId: number(options.imageId),
		}], () => renderResult(real.renderImage(data, dimensions, options))),
		getKittyImageMetadata: line => call("getKittyImageMetadata", [line],
			() => orNull(real.getKittyImageMetadata(line))),
		getKittyImagePlacement: line => call("getKittyImagePlacement", [line],
			() => orNull(real.getKittyImagePlacement(line))),
		cropKittyImageLine: (line, hiddenRows, visibleRows) =>
			call("cropKittyImageLine", [line, hiddenRows, visibleRows],
				() => real.cropKittyImageLine(line, hiddenRows, visibleRows)),
		hyperlink: (text, url) => call("hyperlink", [text, url], () => real.hyperlink(text, url)),
		imageFallback: (mimeType, dimensions, filename) => call("imageFallback", [
			mimeType,
			dimensions ? { widthPx: dimensions.widthPx, heightPx: dimensions.heightPx } : null,
			filename ?? null,
		], () => real.imageFallback(mimeType, dimensions, filename)),
	};
}

/** Bindings for `../src/components/image.ts`. */
function imageComponent(state, real) {
	const created = [];
	const call = (op, args, run) =>
		state.phase === "pi" ? state.call(op, args, run, snapshot()) : state.call(op, args, null, snapshot());
	return {
		Image: class Image {
			#handle;

			constructor(base64Data, mimeType, theme, options = {}, dimensions) {
				options ??= {};
				this.#handle = call("imageNew", [base64Data, mimeType, themeWrapper(theme), {
					maxWidthCells: number(options.maxWidthCells),
					maxHeightCells: number(options.maxHeightCells),
					filename: options.filename ?? null,
					imageId: number(options.imageId),
				}, dimensions ? { widthPx: dimensions.widthPx, heightPx: dimensions.heightPx } : null], () => {
					created.push(new real.Image(base64Data, mimeType, theme, options, dimensions));
					return created.length - 1;
				});
			}

			render(width) {
				return call("imageRender", [this.#handle, width], () => created[this.#handle].render(width));
			}

			getImageId() {
				return call("imageGetImageId", [this.#handle], () => orNull(created[this.#handle].getImageId()));
			}

			invalidate() {
				return call("imageInvalidate", [this.#handle], () => orNull(created[this.#handle].invalidate()));
			}
		},
	};
}

export function bind(state, index, real) {
	switch (targets[index].specifier) {
		case "../src/terminal-image.ts": return terminalImage(state, real);
		case "../src/components/image.ts": return imageComponent(state, real);
		case "../src/utils.ts": return {
			visibleWidth: text => state.phase === "pi"
				? state.call("visibleWidth", [text], () => real.visibleWidth(text), snapshot())
				: state.call("visibleWidth", [text], null, snapshot()),
		};
		default: throw Error("unknown shim target " + targets[index].specifier);
	}
}
